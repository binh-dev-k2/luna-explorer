//! Hardware DXGI/Media Foundation (`IMFMediaEngine`) audio & video player on the app's D3D device.
//! Video frames blit directly into a dedicated `IDXGISwapChain1` attached to its own DComp visual
//! (`TransferVideoFrame` + `Present`) without triggering full-window redraws.

#[path = "preview_media_notify.rs"]
mod notify;

use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use luna_render::GpuDevice;
use notify::{ensure_mf_startup, file_url, make_notify, EngineEvent};
use windows::core::BSTR;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::DirectComposition::IDCompositionVisual2;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGISwapChain1;
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFMediaEngine, IMFMediaEngineClassFactory,
    IMFMediaEngineNotify, MFCreateAttributes, MFCreateDXGIDeviceManager, MFARGB,
    MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_DXGI_MANAGER, MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

pub const MEDIA_TIMER_ID: usize = 0x4C56;
const LOAD_TIMEOUT: Duration = Duration::from_secs(8);

pub struct MediaPlayer {
    pub is_video: bool,
    pub playing: bool,
    pub loading: bool,
    pub duration: f64,
    pub position: f64,
    pub volume: f32,
    pub muted: bool,
    pub has_video: bool,
    pub error: Option<String>,
    pub video_size: (u32, u32),
    engine: IMFMediaEngine,
    _notify: IMFMediaEngineNotify,
    rx: Receiver<EngineEvent>,
    swapchain: Option<IDXGISwapChain1>,
    swap_size: (u32, u32),
    started_at: Instant,
    last_ui_sync: Instant,
    resume: Option<(f64, bool, f32, bool)>,
}

impl MediaPlayer {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        gpu: &GpuDevice,
        video_visual: Option<&IDCompositionVisual2>,
        dst_rect: (u32, u32),
        path: &str,
        is_video: bool,
        muted: bool,
        notify_hwnd: HWND,
        notify_msg: u32,
    ) -> Option<Self> {
        ensure_mf_startup();
        let (tx, rx) = channel();
        let notify = make_notify(tx, notify_hwnd, notify_msg);

        // SAFETY: Configures IMFMediaEngine in DXGI frame-server mode sharing our D3D11 device.
        let engine: IMFMediaEngine = unsafe {
            let mut token = 0u32;
            let mut mgr = None;
            MFCreateDXGIDeviceManager(&raw mut token, &raw mut mgr).ok()?;
            let mgr = mgr?;
            mgr.ResetDevice(gpu.d3d_device(), token).ok()?;

            let mut attrs = None;
            MFCreateAttributes(&raw mut attrs, 3).ok()?;
            let attrs = attrs?;
            attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify).ok()?;
            if is_video {
                attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &mgr).ok()?;
                attrs
                    .SetUINT32(
                        &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
                        DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
                    )
                    .ok()?;
            }
            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)
                    .ok()?;
            let engine = factory.CreateInstance(0, &attrs).ok()?;
            let _ = engine.SetMuted(muted);
            let _ = engine.SetVolume(0.8);
            let url = file_url(path);
            let bstr = BSTR::from(url);
            engine.SetSource(&bstr).ok()?;
            let _ = engine.Load();
            engine
        };

        let mut player = Self {
            is_video,
            playing: false,
            loading: true,
            duration: 0.0,
            position: 0.0,
            volume: 0.8,
            muted,
            has_video: false,
            error: None,
            video_size: (0, 0),
            engine,
            _notify: notify,
            rx,
            swapchain: None,
            swap_size: (0, 0),
            started_at: Instant::now(),
            last_ui_sync: Instant::now(),
            resume: None,
        };
        if is_video {
            if let Some(vis) = video_visual {
                let _ = player.ensure_swapchain(gpu, vis, dst_rect.0, dst_rect.1);
            }
        }
        Some(player)
    }

    pub fn ensure_swapchain(
        &mut self,
        gpu: &GpuDevice,
        visual: &IDCompositionVisual2,
        w: u32,
        h: u32,
    ) -> windows::core::Result<()> {
        let (tw, th) = (w.max(2), h.max(2));
        if let Some(sc) = &self.swapchain {
            if self.swap_size == (tw, th) {
                return Ok(());
            }
            // SAFETY: Resizing existing composition swapchain attached to `visual`.
            unsafe { sc.ResizeBuffers(2, tw, th, DXGI_FORMAT_B8G8R8A8_UNORM, Default::default())? };
            self.swap_size = (tw, th);
            self.transfer_current_frame();
            return Ok(());
        }
        let sc = gpu.create_composition_swapchain(tw, th)?;
        // SAFETY: Attaching live swapchain from the same D3D/DComp device to our video visual.
        unsafe { visual.SetContent(&sc)? };
        self.swapchain = Some(sc);
        self.swap_size = (tw, th);
        Ok(())
    }

    /// Drains MF notifications, blits any due video frame, and returns `true` when UI bar needs refresh.
    pub fn tick(&mut self) -> bool {
        let mut ui_dirty = false;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                EngineEvent::LoadedMeta | EngineEvent::CanPlay | EngineEvent::Duration => {
                    self.loading = false;
                    // SAFETY: Reading live engine state on the owning UI thread.
                    unsafe {
                        let d = self.engine.GetDuration();
                        if d.is_finite() && d > 0.0 {
                            self.duration = d;
                        }
                        self.has_video = self.engine.HasVideo().as_bool();
                        if self.has_video {
                            let (mut vw, mut vh) = (0u32, 0u32);
                            if self
                                .engine
                                .GetNativeVideoSize(Some(&raw mut vw), Some(&raw mut vh))
                                .is_ok()
                            {
                                self.video_size = (vw, vh);
                            }
                        }
                    }
                    if matches!(ev, EngineEvent::CanPlay) {
                        if let Some((pos, want_play, vol, mute)) = self.resume.take() {
                            self.set_volume(vol);
                            self.muted = mute;
                            // SAFETY: Restores prior muted state on recreated MediaEngine.
                            let _ = unsafe { self.engine.SetMuted(mute) };
                            if pos > 0.05 {
                                self.seek(pos);
                            }
                            if want_play && self.error.is_none() {
                                self.play();
                            }
                        } else if !self.playing && self.error.is_none() {
                            self.play();
                        }
                    }
                    self.transfer_current_frame();
                    ui_dirty = true;
                }
                EngineEvent::FirstFrame => {
                    self.loading = false;
                    self.transfer_current_frame();
                    ui_dirty = true;
                }
                EngineEvent::Playing => {
                    self.playing = true;
                    ui_dirty = true;
                }
                EngineEvent::Paused => {
                    self.playing = false;
                    ui_dirty = true;
                }
                EngineEvent::Ended => {
                    self.playing = false;
                    self.position = self.duration;
                    ui_dirty = true;
                }
                EngineEvent::Error(code) => {
                    self.loading = false;
                    self.playing = false;
                    self.error = Some(format!(
                        "Unsupported codec or unreadable media (err {code})"
                    ));
                    ui_dirty = true;
                }
            }
        }
        if self.loading && self.error.is_none() && self.started_at.elapsed() >= LOAD_TIMEOUT {
            self.loading = false;
            self.error = Some("Media load timed out (unsupported or corrupt file)".to_owned());
            ui_dirty = true;
        }
        if self.playing && self.error.is_none() {
            if self.has_video && self.is_video {
                // SAFETY: Polling MF for ready video frame and transferring directly to swapchain.
                let due =
                    unsafe { self.engine.OnVideoStreamTick() }.is_ok_and(|pts| pts != i64::MIN);
                if due {
                    self.transfer_current_frame();
                }
            }
            if self.last_ui_sync.elapsed() >= Duration::from_millis(250) {
                self.last_ui_sync = Instant::now();
                // SAFETY: Reads current playback time.
                let t = unsafe { self.engine.GetCurrentTime() };
                if t.is_finite() {
                    self.position = t.max(0.0);
                }
                ui_dirty = true;
            }
        }
        ui_dirty
    }

    pub fn transfer_current_frame(&self) {
        let Some(sc) = &self.swapchain else { return };
        if !self.has_video || self.error.is_some() {
            return;
        }
        // SAFETY: Blits current decoded frame onto swapchain backbuffer and presents directly to DComp.
        unsafe {
            let Ok(surf) = sc.GetBuffer::<ID3D11Texture2D>(0) else {
                return;
            };
            let dst = RECT {
                left: 0,
                top: 0,
                right: self.swap_size.0 as i32,
                bottom: self.swap_size.1 as i32,
            };
            let border = MFARGB {
                rgbBlue: 18,
                rgbGreen: 18,
                rgbRed: 20,
                rgbAlpha: 255,
            };
            if self
                .engine
                .TransferVideoFrame(&surf, None, &raw const dst, Some(&raw const border))
                .is_ok()
            {
                let _ = sc.Present(0, Default::default());
            }
        }
    }

    pub fn set_resume(&mut self, pos: f64, playing: bool, volume: f32, muted: bool) {
        self.resume = Some((pos, playing, volume, muted));
    }

    pub fn play(&mut self) {
        if self.error.is_some() {
            return;
        }
        // SAFETY: Live MediaEngine on UI thread.
        if unsafe { self.engine.Play() }.is_ok() {
            self.playing = true;
        }
    }

    pub fn toggle_play(&mut self) {
        // SAFETY: Reads live paused flag and toggles cleanly.
        unsafe {
            if self.engine.IsPaused().as_bool() {
                let _ = self.engine.Play();
                self.playing = true;
            } else {
                let _ = self.engine.Pause();
                self.playing = false;
            }
        }
    }

    pub fn seek(&mut self, secs: f64) {
        if self.duration <= 0.0 || self.error.is_some() {
            return;
        }
        let target = secs.clamp(0.0, self.duration);
        self.position = target;
        // SAFETY: Live MediaEngine seek.
        unsafe {
            let _ = self.engine.SetCurrentTime(target);
        }
        self.transfer_current_frame();
    }

    pub fn seek_rel(&mut self, delta: f64) {
        // SAFETY: Reads current playback position for relative ±5s jump.
        let cur = unsafe { self.engine.GetCurrentTime() };
        let base = if cur.is_finite() { cur } else { self.position };
        self.seek(base + delta);
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        // SAFETY: Updates MediaEngine mute state.
        let _ = unsafe { self.engine.SetMuted(self.muted) };
    }

    pub fn set_volume(&mut self, vol: f32) {
        self.volume = vol.clamp(0.0, 1.0);
        if self.volume > 0.0 && self.muted {
            self.muted = false;
            let _ = unsafe { self.engine.SetMuted(false) };
        }
        // SAFETY: Updates MediaEngine volume.
        let _ = unsafe { self.engine.SetVolume(f64::from(self.volume)) };
    }

    pub fn shutdown(&mut self) {
        self.playing = false;
        self.swapchain = None;
        // SAFETY: Shuts down IMFMediaEngine cleanly before dropping COM reference.
        let _ = unsafe { self.engine.Shutdown() };
    }
}
impl Drop for MediaPlayer {
    fn drop(&mut self) {
        self.shutdown();
    }
}
