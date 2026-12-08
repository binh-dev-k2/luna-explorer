//! Keeps the previous frame on screen while a folder listing and its visible icons load, so
//! navigating swaps the data in place instead of flashing empty or fallback glyphs. A short
//! timeout shows whatever state is ready for slow folders (network shares, huge directories).

use super::*;
use crate::model::LoadState;

pub(super) const NAV_HOLD_TIMER: usize = 0x4C53;
const NAV_HOLD_MS: u32 = 150;
const INITIAL_ICON_WAIT: Duration = Duration::from_millis(40);

impl App {
    /// Called just before a folder listing starts.
    pub(super) fn hold_frame_for_listing(&mut self) {
        self.nav_hold = Some(Instant::now());
        // SAFETY: One-shot timer on our own window; killed when it fires or the hold ends.
        unsafe { SetTimer(Some(self.hwnd), NAV_HOLD_TIMER, NAV_HOLD_MS, None) };
    }

    /// `true` while rendering should wait for the listing (and, after frame 1, visible icons).
    pub(super) fn holding_frame(&mut self) -> bool {
        let Some(started) = self.nav_hold else {
            return false;
        };
        if started.elapsed().as_millis() >= u128::from(NAV_HOLD_MS) {
            self.end_frame_hold();
            return false;
        }
        if self.model.state == LoadState::Loading && self.model.entries.is_empty() {
            return true;
        }
        // Frame 1 uses the bounded 40 ms `wait_initial_icons` path in `render()`, not the 150 ms hold.
        if !self.first_frame_done {
            self.end_frame_hold();
            return false;
        }
        let keys = self.visible_icon_keys();
        self.icons.flush_requests();
        self.icons.drain_ready();
        if !self.icons.all_resolved(&keys) {
            return true;
        }
        self.end_frame_hold();
        false
    }

    /// Collects icon requests for currently visible items and waits up to `40 ms` before frame 1.
    pub(super) fn wait_initial_icons(&mut self) {
        self.initial_icons_waited = true;
        let _s = crate::bench_span("wait_icons");
        let keys = self.visible_icon_keys();
        self.icons.wait_for(&keys, INITIAL_ICON_WAIT);
    }

    fn visible_icon_keys(&self) -> Vec<String> {
        if self.is_home() {
            return self
                .home_cards
                .iter()
                .map(|c| match c.kind {
                    home::CardKind::Place(_)
                    | home::CardKind::Drive(_)
                    | home::CardKind::Mtp(_) => self.icons.prefetch_path(&c.path),
                    home::CardKind::Recent { is_dir } | home::CardKind::Favorite { is_dir } => {
                        let e = luna_core::FileEntry {
                            name: c.label.clone(),
                            is_dir,
                            size: 0,
                            modified: 0,
                            created: 0,
                            attrs: 0,
                        };
                        self.icons.prefetch_small(&e)
                    }
                })
                .collect();
        }
        let row_h = self.row_height().max(1.0);
        let vh = self.scene.list_height().max(self.vp.height);
        let first_row = (self.vp.offset / row_h).floor().max(0.0) as usize;
        let vis_rows = (vh / row_h).ceil().max(1.0) as usize + 1;
        if self.is_columns_view() {
            let mut keys = Vec::new();
            for col in &self.view2.miller.cols {
                let first = (col.scroll / row_h).floor().max(0.0) as usize;
                for e in col.model.entries.iter().skip(first).take(vis_rows) {
                    keys.push(self.icons.prefetch_small(e));
                }
            }
            return keys;
        }
        let grid = !self.is_recycle() && self.view == crate::layout::View::Grid;
        let cols = if grid { self.grid().cols.max(1) } else { 1 };
        let n = self.model.entries.len();
        let start = (first_row * cols).min(n);
        let end = ((first_row + vis_rows) * cols).min(n);
        self.model.entries[start..end]
            .iter()
            .map(|e| {
                if grid {
                    self.icons.prefetch_large(e)
                } else {
                    self.icons.prefetch_small(e)
                }
            })
            .collect()
    }

    fn end_frame_hold(&mut self) {
        self.nav_hold = None;
        // SAFETY: Stopping our own frame-hold timer.
        let _ = unsafe { KillTimer(Some(self.hwnd), NAV_HOLD_TIMER) };
    }

    /// Timeout: show whatever state we have (usually "Loading…").
    pub(super) fn on_nav_hold_timer(&mut self) -> Result<()> {
        self.end_frame_hold();
        self.request_frame_ok()
    }
}
