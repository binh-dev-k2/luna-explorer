//! Split view: two folder panes side by side. The focused pane's state lives in the `App`
//! fields; the other pane is parked like a background tab and its visuals keep their last frame.

use super::*;

impl App {
    /// Ctrl+\ or the status bar button. A new right pane opens the current folder.
    pub(super) fn toggle_split(&mut self) -> Result<()> {
        if self.scene.split {
            self.split_other = None;
            self.scene.split = false;
            self.scene.side = 0;
            self.relayout()?;
            return Ok(());
        }
        let mut model = DirModel::new();
        if self.is_home() || self.is_recycle() {
            model.show_home(HOME);
        } else {
            model.open(self.model.path.clone(), self.listing_notify());
        }
        self.split_other = Some(tabs::TabState::fresh(model, self.view));
        self.scene.split = true;
        self.scene.side = 0;
        self.relayout()?;
        self.refresh_other_pane()
    }

    /// Recomputes the layout for the current split/preview state.
    pub(super) fn relayout(&mut self) -> Result<()> {
        let (w, h, s) = (self.scene.width, self.scene.height, self.scene.scale);
        self.scene.layout(w, h, s)?;
        self.vp.height = self.scene.list_height();
        self.rebuild_sidebar();
        self.dirty_list = true;
        self.dirty_chrome = true;
        Ok(())
    }

    /// F6 / clicking the other pane: swap focus between panes.
    pub(super) fn focus_other(&mut self) -> Result<()> {
        let Some(other) = self.split_other.take() else {
            return Ok(());
        };
        // Repaint this pane's header without the focus mark before it goes to the background.
        self.header_focus = false;
        let unmarked = self.paint_content_header();
        self.header_focus = true;
        unmarked?;
        let parked = self.park_current();
        self.split_other = Some(parked);
        self.scene.swap_panes()?;
        self.activate(other)
    }

    /// Focuses the pane under a content-area click. Returns `true` when focus moved.
    pub(super) fn focus_pane_at(&mut self, x: f32, y: f32) -> Result<bool> {
        let content = y >= self.scene.content_top() as f32 && y < self.scene.status_y() as f32;
        if !self.scene.split
            || !content
            || self.scene.side_at(x) == self.scene.side
            || x < self.scene.sidebar_w as f32
        {
            return Ok(false);
        }
        self.focus_other()?;
        self.request_frame();
        Ok(true)
    }

    /// Schedules re-rendering the background pane on the next frame (after resize, theme or split changes).
    pub(super) fn refresh_other_pane(&mut self) -> Result<()> {
        if !self.scene.split || self.split_other.is_none() {
            return Ok(());
        }
        self.split_refresh_other = true;
        self.request_frame_ok()
    }

    /// Opens `target` inside the opposite split pane (enabling split view if currently closed).
    pub(super) fn open_in_other_pane(&mut self, target: String) -> Result<()> {
        let mut model = DirModel::new();
        if target == HOME {
            model.show_home(HOME);
        } else {
            model.open(target, self.listing_notify());
        }
        self.split_other = Some(tabs::TabState::fresh(model, self.view));
        if !self.scene.split {
            self.scene.split = true;
            self.scene.side = 0;
            self.relayout()?;
        }
        self.refresh_other_pane()
    }

    /// Swaps the left and right panes while keeping focus in the active folder.
    pub(super) fn swap_split_panes(&mut self) -> Result<()> {
        if !self.scene.split || self.split_other.is_none() {
            return Ok(());
        }
        let other = self.split_other.take().unwrap();
        let cur = self.park_current();
        self.split_other = Some(cur);
        self.scene.swap_panes()?;
        self.activate(other)?;
        self.refresh_other_pane()
    }

    /// Updates split divider ratio from window `x` coordinate (`25..=75`%).
    pub(super) fn drag_split_to(&mut self, x: f32, save: bool) -> Result<()> {
        let cw = self.scene.content_w().max(1) as f32;
        let lx = (x - self.scene.sidebar_w as f32).clamp(0.0, cw);
        let pct = ((lx / cw) * 100.0).round().clamp(25.0, 75.0) as u8;
        let mut d = crate::display::opts();
        if d.split_ratio_pct != pct {
            d.split_ratio_pct = pct;
            crate::display::set(d);
            self.relayout()?;
            self.refresh_other_pane()?;
            self.request_frame();
        }
        if save {
            let _ = self.prefs.update(|s| d.store(s));
        }
        Ok(())
    }
}
