//! Keeps the previous frame on screen while a folder listing loads, so navigating swaps the
//! data in place instead of flashing an empty list first. A short timeout shows the loading
//! state for slow folders (network shares, huge directories).

use super::*;
use crate::model::LoadState;

pub(super) const NAV_HOLD_TIMER: usize = 0x4C53;
const NAV_HOLD_MS: u32 = 150;

impl App {
    /// Called just before a folder listing starts.
    pub(super) fn hold_frame_for_listing(&mut self) {
        self.nav_hold = Some(Instant::now());
        // SAFETY: One-shot timer on our own window; killed when it fires or the hold ends.
        unsafe { SetTimer(Some(self.hwnd), NAV_HOLD_TIMER, NAV_HOLD_MS, None) };
    }

    /// `true` while rendering should wait for the listing (nothing to show yet, not timed out).
    pub(super) fn holding_frame(&mut self) -> bool {
        let Some(started) = self.nav_hold else {
            return false;
        };
        let waiting = self.model.state == LoadState::Loading && self.model.entries.is_empty();
        if waiting && started.elapsed().as_millis() < u128::from(NAV_HOLD_MS) {
            return true;
        }
        self.end_frame_hold();
        false
    }

    fn end_frame_hold(&mut self) {
        self.nav_hold = None;
        // SAFETY: Stopping our own frame-hold timer.
        let _ = unsafe { KillTimer(Some(self.hwnd), NAV_HOLD_TIMER) };
    }

    /// Timeout: show whatever state we have (usually "Loading…").
    pub(super) fn on_nav_hold_timer(&mut self) -> Result<()> {
        self.end_frame_hold();
        self.render()
    }
}
