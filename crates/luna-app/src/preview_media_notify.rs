//! COM `IMFMediaEngineNotify` bridge and Media Foundation startup helpers for [`MediaPlayer`].

use std::ffi::c_void;
use std::sync::mpsc::Sender;
use std::sync::Once;

use windows::core::implement;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::MediaFoundation::{
    IMFMediaEngineNotify, IMFMediaEngineNotify_Impl, MFStartup, MFSTARTUP_NOSOCKET,
    MF_MEDIA_ENGINE_EVENT, MF_MEDIA_ENGINE_EVENT_CANPLAY, MF_MEDIA_ENGINE_EVENT_DURATIONCHANGE,
    MF_MEDIA_ENGINE_EVENT_ENDED, MF_MEDIA_ENGINE_EVENT_ERROR,
    MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY, MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA,
    MF_MEDIA_ENGINE_EVENT_PAUSE, MF_MEDIA_ENGINE_EVENT_PLAYING, MF_VERSION,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

static MF_INIT: Once = Once::new();

#[derive(Clone, Copy, Debug)]
pub(super) enum EngineEvent {
    LoadedMeta,
    CanPlay,
    FirstFrame,
    Playing,
    Paused,
    Ended,
    Duration,
    Error(u32),
}

#[implement(IMFMediaEngineNotify)]
struct Notify {
    tx: Sender<EngineEvent>,
    hwnd: usize,
    msg: u32,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, param1: usize, _param2: u32) -> windows::core::Result<()> {
        let ev = match MF_MEDIA_ENGINE_EVENT(event as i32) {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA => Some(EngineEvent::LoadedMeta),
            MF_MEDIA_ENGINE_EVENT_CANPLAY => Some(EngineEvent::CanPlay),
            MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY => Some(EngineEvent::FirstFrame),
            MF_MEDIA_ENGINE_EVENT_PLAYING => Some(EngineEvent::Playing),
            MF_MEDIA_ENGINE_EVENT_PAUSE => Some(EngineEvent::Paused),
            MF_MEDIA_ENGINE_EVENT_ENDED => Some(EngineEvent::Ended),
            MF_MEDIA_ENGINE_EVENT_DURATIONCHANGE => Some(EngineEvent::Duration),
            MF_MEDIA_ENGINE_EVENT_ERROR => Some(EngineEvent::Error(param1 as u32)),
            _ => None,
        };
        if let Some(ev) = ev {
            let _ = self.tx.send(ev);
            if self.msg != 0 {
                // SAFETY: Notifies owner window of a media state transition from MF worker thread.
                let _ = unsafe {
                    PostMessageW(
                        Some(HWND(self.hwnd as *mut c_void)),
                        self.msg,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
        }
        Ok(())
    }
}

pub(super) fn ensure_mf_startup() {
    MF_INIT.call_once(|| {
        // SAFETY: Process-wide Media Foundation startup; safe once per process.
        let _ = unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) };
    });
}

pub(super) fn make_notify(tx: Sender<EngineEvent>, hwnd: HWND, msg: u32) -> IMFMediaEngineNotify {
    Notify {
        tx,
        hwnd: hwnd.0 as usize,
        msg,
    }
    .into()
}

pub(super) fn file_url(path: &str) -> String {
    let norm = path.replace('\\', "/");
    if let Some(rest) = norm.strip_prefix("//") {
        format!("file://{rest}")
    } else {
        format!("file:///{norm}")
    }
}

#[cfg(test)]
mod tests {
    use super::super::MediaPlayer;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

    #[test]
    fn media_engine_opens_1080p_mp4_if_present() {
        let p = r"D:\tmp\task11test\sample_1080p_30s.mp4";
        if !std::path::Path::new(p).exists() {
            return;
        }
        // SAFETY: Test COM apartment for IMFMediaEngine probe.
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let gpu = luna_render::GpuDevice::new().expect("gpu");
        // SAFETY: Test visual for swapchain attach probe.
        let vis = unsafe { gpu.dcomp.CreateVisual().expect("vis") };
        let mut pl = MediaPlayer::open(
            &gpu,
            Some(&vis),
            (320, 180),
            p,
            true,
            true,
            windows::Win32::Foundation::HWND::default(),
            0,
        )
        .expect("MediaPlayer::open failed");
        for _ in 0..40 {
            let _ = pl.tick();
            std::thread::sleep(std::time::Duration::from_millis(40));
            if pl.playing && pl.position > 0.1 {
                break;
            }
        }
        eprintln!(
            "MF STATE: loading={} playing={} has_video={} size={:?} dur={:.2} pos={:.2} err={:?}",
            pl.loading, pl.playing, pl.has_video, pl.video_size, pl.duration, pl.position, pl.error
        );
        pl.shutdown();
        if init.is_ok() {
            // SAFETY: Balances CoInitializeEx above.
            unsafe { CoUninitialize() };
        }
    }
}
