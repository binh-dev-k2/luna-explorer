//! Quick Preview from the main window: Space toggles it, selection changes debounce-update it
//! while idle (paused during rubber-band drags), and its arrow keys step through the folder.

use super::*;
use crate::quicklook;

pub(super) const QUICKLOOK_TIMER: usize = 0x4C51;
const QUICKLOOK_DEBOUNCE_MS: u32 = 150;

impl App {
    /// The entry Quick Preview shows: the single selection, else the focused row.
    fn quicklook_target(&self) -> Option<(String, String, String, bool)> {
        if self.is_columns_view() {
            let (e, full) = self.miller_preview_target()?;
            return Some((full, e.ext().to_owned(), e.name, e.is_dir));
        }
        let i = self.sel.single().or(self.sel.focus)?;
        let e = self.model.entries.get(i)?;
        let full = self.entry_full_path(i)?;
        Some((full, e.ext().to_owned(), e.name.clone(), e.is_dir))
    }

    /// Space.
    pub(super) fn toggle_quicklook(&mut self) {
        if quicklook::is_open() {
            self.cancel_quicklook_timer();
            quicklook::close();
            return;
        }
        self.quicklook_follow();
    }

    /// Schedules a debounced Quick Preview update (~150 ms) after selection changes.
    pub(super) fn schedule_quicklook(&self) {
        // SAFETY: One-shot debounce timer on our own window (killed when fired or closed).
        unsafe {
            SetTimer(
                Some(self.hwnd),
                QUICKLOOK_TIMER,
                QUICKLOOK_DEBOUNCE_MS,
                None,
            )
        };
    }

    pub(super) fn cancel_quicklook_timer(&self) {
        // SAFETY: Stopping our own Quick Preview debounce timer.
        let _ = unsafe { KillTimer(Some(self.hwnd), QUICKLOOK_TIMER) };
    }

    /// One-shot timer tick: stops the timer and updates Quick Preview unless dragging.
    pub(super) fn on_quicklook_timer(&mut self) {
        self.cancel_quicklook_timer();
        if quicklook::is_open() && self.rubber.is_none() {
            self.quicklook_follow();
        }
    }

    /// Shows the current item (when the window is open, or to open it).
    pub(super) fn quicklook_follow(&mut self) {
        if self.is_home() || self.is_recycle() {
            return;
        }
        if let Some((path, ext, name, is_dir)) = self.quicklook_target() {
            quicklook::show(self.hwnd, &path, &ext, &name, is_dir);
        }
    }

    /// `WM_QL_NAV`: previous/next item, or the window closed.
    pub(super) fn on_quicklook_nav(&mut self, which: usize) -> Result<()> {
        if which == 2 {
            self.cancel_quicklook_timer();
            return Ok(());
        }
        let n = self.model.entries.len();
        if n == 0 {
            return Ok(());
        }
        let cur = self.sel.single().or(self.sel.focus).unwrap_or(0);
        let next = if which == 0 {
            cur.saturating_sub(1)
        } else {
            (cur + 1).min(n - 1)
        };
        self.change_selection(|s| s.click(next), Some(next))
    }
}
