//! Sidebar painting, rebuilding, collapsing, and hit testing for the main window.

use super::*;

impl App {
    pub(super) fn paint_sidebar(&mut self) -> Result<()> {
        let cur = self.model.path.clone();
        self.sync_sidebar_spring();
        let ind_y = self
            .motion
            .sidebar_y
            .initialized
            .then_some(self.motion.sidebar_y.value);
        self.scene.paint_sidebar(
            &self.gpu,
            &self.fonts,
            &self.side_items,
            &cur,
            self.side_hover,
            ind_y,
        )
    }

    pub(super) fn rebuild_sidebar(&mut self) {
        let tags = self.view2.tags.sidebar_tags();
        let sections_collapsed = crate::display::opts().sidebar_sections_collapsed;
        let items = sidebar::build_with_tags(
            &self.places,
            &self.prefs.pins,
            &self.drives,
            &tags,
            self.scene.scale,
            self.scene.sidebar_collapsed,
            sections_collapsed,
        );
        let side_h = self.scene.side_height() as f32;
        let visible = sidebar::list_height(side_h, self.scene.scale);
        let (items, scroll) = sidebar::scrolled(items, self.side_scroll, visible, self.scene.scale);
        self.side_items = items;
        self.side_scroll = scroll;
        let recent_slice = if crate::display::opts().show_home_recent {
            self.recent.as_slice()
        } else {
            &[]
        };
        let input = home::Input {
            places: &self.places,
            drives: &self.drives,
            recent: recent_slice,
            now: luna_core::format::now_filetime(),
        };
        let height = self
            .scene
            .status_y()
            .saturating_sub(self.scene.content_top()) as f32;
        let (cards, sections) =
            home::build(&input, self.scene.list_w() as f32, height, self.scene.scale);
        self.home_cards = cards;
        self.home_sections = sections;
    }

    /// Clickable sidebar region under a window point.
    pub(super) fn sidebar_hit(&self, x: f32, y: f32) -> Option<sidebar::SideHit> {
        let top = self.scene.content_top() as f32;
        let side_h = self.scene.side_height() as f32;
        if y < top || y >= top + side_h || x < 0.0 || x >= self.scene.sidebar_w as f32 {
            return None;
        }
        sidebar::hit_at(&self.side_items, y - top, side_h, self.scene.scale)
    }

    /// Ctrl+B or sidebar toggle button: collapses/expands the sidebar and persists the state.
    pub(super) fn toggle_sidebar(&mut self) -> Result<()> {
        let next = !self.scene.sidebar_collapsed;
        self.scene.sidebar_collapsed = next;
        let mut d = crate::display::opts();
        d.sidebar_collapsed = next;
        crate::display::set(d);
        if let Err(e) = self.prefs.update(|s| d.store(s)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
        self.side_hover = None;
        self.side_drag = None;
        self.relayout()?;
        self.render()?;
        self.refresh_other_pane()
    }

    /// Click on a sidebar section header: toggles that section's collapse state and persists it.
    pub(super) fn toggle_sidebar_section(&mut self, sec: sidebar::Section) -> Result<()> {
        let mut d = crate::display::opts();
        d.sidebar_sections_collapsed ^= sec.bit();
        crate::display::set(d);
        if let Err(e) = self.prefs.update(|s| d.store(s)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
            self.dirty_status = true;
        }
        self.side_hover = None;
        self.rebuild_sidebar();
        self.paint_sidebar()?;
        self.render()
    }
}
