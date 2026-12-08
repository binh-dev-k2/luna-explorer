//! Monitor-matched GPU adapter tracking and live device/scene recreation when a window
//! moves across monitors backed by different GPUs or on `WM_DISPLAYCHANGE`.

use super::*;
use crate::preview_media_ctl::{MediaPlayer, MEDIA_TIMER_ID};
use luna_core::preview::Preview;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Gdi::HMONITOR;

const GPU_LOST_WINDOW: Duration = Duration::from_secs(30);
const GPU_WARP_RECOVERY_COOLDOWN: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct GpuHealthState {
    lost_times: Vec<Instant>,
    warp_since: Option<Instant>,
    last_recovery_attempt: Option<Instant>,
}

impl GpuHealthState {
    pub fn should_enter_warp(
        &mut self,
        lost: bool,
        overload: bool,
        is_software: bool,
        now: Instant,
    ) -> bool {
        if is_software {
            return false;
        }
        self.lost_times
            .retain(|t| now.saturating_duration_since(*t) <= GPU_LOST_WINDOW);
        if lost {
            self.lost_times.push(now);
            if self.lost_times.len() >= 2 {
                self.lost_times.clear();
                self.warp_since = Some(now);
                return true;
            }
        }
        if overload {
            self.warp_since = Some(now);
            return true;
        }
        false
    }

    pub fn should_try_hardware_recovery(&self, is_software: bool, now: Instant) -> bool {
        if !is_software {
            return false;
        }
        let warp_ok = self
            .warp_since
            .is_some_and(|t| now.saturating_duration_since(t) >= GPU_WARP_RECOVERY_COOLDOWN);
        let attempt_ok = self
            .last_recovery_attempt
            .is_none_or(|t| now.saturating_duration_since(t) >= GPU_WARP_RECOVERY_COOLDOWN);
        warp_ok && attempt_ok
    }

    pub fn mark_recovery_attempt(&mut self, now: Instant, succeeded: bool) {
        self.last_recovery_attempt = Some(now);
        if succeeded {
            self.warp_since = None;
            self.lost_times.clear();
        }
    }
}

impl App {
    /// Checks device health: falls back to CPU WARP on repeated device-lost or sustained slow
    /// frames, and restores hardware GPU without flicker after stability cooldown.
    pub(super) fn check_gpu_health(&mut self) -> Result<()> {
        let now = Instant::now();
        let lost = self.gpu.is_lost();
        let overload = crate::perf::sustained_gpu_overload();
        let is_sw = self.gpu.is_software;
        if self
            .view2
            .gpu_health
            .should_enter_warp(lost, overload, is_sw, now)
        {
            crate::perf::reset_overload_streak();
            crate::perf::log_note("[perf] gpu_warp_fallback reason=lost_or_overload");
            let mon = luna_render::monitor_for_window(self.hwnd);
            return self.recreate_gpu_kind(mon, true);
        }
        if !lost
            && !overload
            && self
                .view2
                .gpu_health
                .should_try_hardware_recovery(is_sw, now)
        {
            let mon = luna_render::monitor_for_window(self.hwnd);
            let res = self.recreate_gpu_kind(mon, false);
            let ok = res.is_ok() && !self.gpu.is_software && !self.gpu.is_lost();
            self.view2.gpu_health.mark_recovery_attempt(now, ok);
            if ok {
                crate::perf::log_note("[perf] gpu_hardware_restored");
            }
            return res;
        }
        Ok(())
    }
    /// Checks whether the window's monitor switched to a different GPU adapter (or the display
    /// topology changed / device was lost) and recreates GPU + DComp + Scene + device resources.
    pub(super) fn sync_monitor_gpu(&mut self, display_changed: bool) -> Result<()> {
        let mon = luna_render::monitor_for_window(self.hwnd);
        let mon_raw = mon.0 as isize;
        if !display_changed && mon_raw == self.gpu_monitor && !self.gpu.is_lost() {
            return Ok(());
        }
        let next_luid = luna_render::adapter_luid_for_monitor(mon);
        let adapter_differs = next_luid.is_some_and(|l| l != self.gpu.adapter_luid);
        if !adapter_differs && !self.gpu.is_lost() {
            self.gpu_monitor = mon_raw;
            return Ok(());
        }
        match self.recreate_gpu(mon) {
            Ok(()) => {
                self.gpu_monitor = mon_raw;
                crate::quicklook::sync_monitor_gpu(display_changed);
                Ok(())
            }
            Err(e) => {
                crate::perf::log_note(&format!(
                    "[perf] gpu_recreate_failed monitor=0x{:x} err={e}",
                    mon_raw as usize
                ));
                Err(e)
            }
        }
    }

    fn recreate_gpu(&mut self, monitor: HMONITOR) -> Result<()> {
        self.recreate_gpu_kind(monitor, false)
    }

    fn recreate_gpu_kind(&mut self, monitor: HMONITOR, use_warp: bool) -> Result<()> {
        let (w, h, scale) = (self.scene.width, self.scene.height, self.scene.scale);
        let (split, side, preview_open, sidebar_collapsed) = (
            self.scene.split,
            self.scene.side,
            self.scene.preview_open,
            self.scene.sidebar_collapsed,
        );
        let next_gpu = if use_warp {
            GpuDevice::new_warp()?
        } else {
            GpuDevice::new_for_monitor(monitor)?
        };
        let next_fonts = Fonts::new(&next_gpu.dwrite, scale)?;

        // Snapshot live media playback position/state before tearing down old D3D/DXGI device.
        let media_resume = self
            .media_player
            .as_ref()
            .map(|pl| (pl.position, pl.playing, pl.volume, pl.muted));
        self.stop_media_player();
        self.preview_ui.md_images.clear();
        self.icons.drop_gpu_bitmaps();

        // Detach and commit empty state on the old DComp target BEFORE creating a new target
        // for the same HWND (prevents DCOMPOSITION_ERROR_WINDOW_ALREADY_COMPOSED).
        let old_dcomp = self.gpu.dcomp.clone();
        self.scene.release(&old_dcomp);
        drop(old_dcomp);
        let prev_gpu = std::mem::replace(&mut self.gpu, next_gpu);
        drop(prev_gpu);

        let mut scene = match Scene::new(&self.gpu, self.hwnd) {
            Ok(s) => s,
            Err(e) => {
                crate::perf::log_note(&format!("[perf] scene_new_failed err={e}"));
                if let Ok(fb_gpu) =
                    GpuDevice::new_for_monitor(HMONITOR(self.gpu_monitor as *mut c_void))
                        .or_else(|_| GpuDevice::new())
                {
                    self.gpu = fb_gpu;
                    if let Ok(fb_scene) = Scene::new(&self.gpu, self.hwnd) {
                        self.scene = fb_scene;
                        self.scene.split = split;
                        self.scene.side = side;
                        self.scene.preview_open = preview_open;
                        self.scene.sidebar_collapsed = sidebar_collapsed;
                        let _ = self.scene.layout(w, h, scale);
                        if let Ok(f) = Fonts::new(&self.gpu.dwrite, scale) {
                            self.fonts = f;
                        }
                        self.dirty_list = true;
                        self.dirty_chrome = true;
                        self.dirty_preview = true;
                        self.dirty_tabs = true;
                        self.request_frame();
                    }
                }
                return Err(e);
            }
        };
        scene.split = split;
        scene.side = side;
        scene.preview_open = preview_open;
        scene.sidebar_collapsed = sidebar_collapsed;
        self.scene = scene;
        self.fonts = next_fonts;
        self.scene.layout(w, h, scale)?;
        self.rebuild_sidebar();
        self.rebuild_groups();
        self.vp.height = self.scene.list_height();
        crate::perf::set_adapter(&self.gpu.adapter_name);

        if let Some((pos, want_play, vol, muted)) = media_resume {
            self.reopen_preview_media(pos, want_play, vol, muted);
        }
        if self.scene.split && self.split_other.is_some() {
            self.refresh_other_pane()?;
        }
        self.scene.force_thumb_repaint();
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.dirty_preview = true;
        self.dirty_tabs = true;
        self.request_frame();
        Ok(())
    }

    fn reopen_preview_media(&mut self, pos: f64, want_play: bool, volume: f32, muted: bool) {
        let mut opened = match &self.preview {
            Preview::Video { path } => {
                let pw = (self.scene.preview_w.max(240) as f32 - 32.0 * self.scene.scale).max(120.0)
                    as u32;
                let ph = ((pw as f32 * 9.0 / 16.0).clamp(130.0, 300.0)) as u32;
                MediaPlayer::open(
                    &self.gpu,
                    Some(self.scene.preview_video_visual()),
                    (pw, ph),
                    path,
                    true,
                    muted,
                    self.hwnd,
                    WM_PREVIEW,
                )
            }
            Preview::Audio(meta) => MediaPlayer::open(
                &self.gpu,
                None,
                (2, 2),
                &meta.path,
                false,
                muted,
                self.hwnd,
                WM_PREVIEW,
            ),
            _ => None,
        };
        if let Some(ref mut pl) = opened {
            pl.set_resume(pos, want_play, volume, muted);
            // SAFETY: Re-arms 33ms media frame timer on our HWND after GPU switch.
            unsafe { SetTimer(Some(self.hwnd), MEDIA_TIMER_ID, 33, None) };
        }
        self.media_player = opened;
    }
}

#[cfg(test)]
mod tests {
    use super::GpuHealthState;
    use std::time::{Duration, Instant};

    #[test]
    fn warp_fallback_triggers_on_repeated_loss_or_overload_and_recovers_after_cooldown() {
        let mut st = GpuHealthState::default();
        let t0 = Instant::now();
        assert!(!st.should_enter_warp(true, false, false, t0));
        assert!(st.should_enter_warp(true, false, false, t0 + Duration::from_secs(5)));
        assert!(!st.should_try_hardware_recovery(true, t0 + Duration::from_secs(10)));
        assert!(st.should_try_hardware_recovery(true, t0 + Duration::from_secs(36)));
        st.mark_recovery_attempt(t0 + Duration::from_secs(36), true);
        assert!(st.should_enter_warp(false, true, false, t0 + Duration::from_secs(40)));
    }
}
