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
        let content = y >= self.scene.toolbar_h() as f32
            && y < self.scene.height.saturating_sub(self.scene.status_h()) as f32;
        if !self.scene.split
            || !content
            || self.scene.side_at(x) == self.scene.side
            || x < self.scene.sidebar_w as f32
        {
            return Ok(false);
        }
        self.focus_other()?;
        self.render()?;
        Ok(true)
    }

    /// Re-renders the background pane (after resize, theme or split changes).
    pub(super) fn refresh_other_pane(&mut self) -> Result<()> {
        if !self.scene.split || self.split_other.is_none() {
            return Ok(());
        }
        self.render()?;
        self.focus_other()?;
        self.render()?;
        self.focus_other()?;
        self.render()
    }
}
