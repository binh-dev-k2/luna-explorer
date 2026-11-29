//! Sidebar painting, rebuilding and hit testing for the main window.

use super::*;

impl App {
    pub(super) fn paint_sidebar(&mut self) -> Result<()> {
        let cur = self.model.path.clone();
        self.scene.paint_sidebar(
            &self.gpu,
            &self.fonts,
            &self.side_items,
            &cur,
            self.side_hover,
        )
    }

    pub(super) fn rebuild_sidebar(&mut self) {
        let items = sidebar::build(
            &self.places,
            &self.prefs.pins,
            &self.drives,
            self.scene.scale,
        );
        let visible = self.scene.height.saturating_sub(self.scene.toolbar_h()) as f32;
        let (items, scroll) = sidebar::scrolled(items, self.side_scroll, visible, self.scene.scale);
        self.side_items = items;
        self.side_scroll = scroll;
        let input = home::Input {
            places: &self.places,
            drives: &self.drives,
            recent: &self.recent,
            now: luna_core::format::now_filetime(),
        };
        let height =
            self.scene
                .height
                .saturating_sub(self.scene.toolbar_h() + self.scene.status_h()) as f32;
        let (cards, sections) =
            home::build(&input, self.scene.list_w() as f32, height, self.scene.scale);
        self.home_cards = cards;
        self.home_sections = sections;
    }

    /// Clickable sidebar item under a window point.
    pub(super) fn sidebar_hit(&self, x: f32, y: f32) -> Option<usize> {
        let top = self.scene.toolbar_h() as f32;
        if y < top || x < 0.0 || x >= self.scene.sidebar_w as f32 {
            return None;
        }
        sidebar::hit(&self.side_items, y - top)
    }
}
