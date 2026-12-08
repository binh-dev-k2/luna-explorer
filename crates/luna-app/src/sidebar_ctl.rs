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
        let pin_rows: Vec<(String, bool)> = self
            .prefs
            .pins
            .iter()
            .map(|p| {
                let missing = self
                    .prefs
                    .pin_status
                    .get(&p.to_lowercase())
                    .is_some_and(|&(ex, _)| !ex);
                (p.clone(), missing)
            })
            .collect();
        let fav_rows: Vec<(String, bool, bool)> = self
            .prefs
            .favorites
            .iter()
            .map(|f| {
                let (exists, is_dir) = self
                    .prefs
                    .pin_status
                    .get(&f.to_lowercase())
                    .copied()
                    .unwrap_or_else(|| (true, std::path::Path::new(f).extension().is_none()));
                (f.clone(), is_dir, !exists)
            })
            .collect();
        let mut items = sidebar::build_with_all(
            &self.places,
            &pin_rows,
            &fav_rows,
            &self.drives,
            &self.mtp.devices,
            &tags,
            self.scene.scale,
            self.scene.sidebar_collapsed,
            sections_collapsed,
        );
        if !self.scene.sidebar_collapsed && self.view2.pages.pages.len() > 1 {
            if let Some(pos) = items.iter().position(|it| {
                matches!(
                    it.kind,
                    sidebar::ItemKind::Section(sidebar::Section::QuickAccess, false)
                )
            }) {
                let h = 26.0 * self.scene.scale;
                let y0 = items[pos].bottom;
                for it in &mut items[pos + 1..] {
                    it.top += h;
                    it.bottom += h;
                }
                let pg = self.view2.pages.active_page();
                items.insert(
                    pos + 1,
                    sidebar::Item {
                        kind: sidebar::ItemKind::PageBar {
                            active: self.view2.pages.active,
                            total: self.view2.pages.pages.len(),
                        },
                        label: pg.name.clone(),
                        path: None,
                        detail: String::new(),
                        usage: None,
                        missing: false,
                        top: y0,
                        bottom: y0 + h,
                    },
                );
            }
        }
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
            favorites: &fav_rows,
            drives: &self.drives,
            devices: &self.mtp.devices,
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
        sidebar::hit_at_x(
            &self.side_items,
            x,
            self.scene.sidebar_w as f32,
            y - top,
            side_h,
            self.scene.scale,
        )
    }

    pub(super) fn switch_sidebar_page(&mut self, idx: usize) -> Result<()> {
        if self.view2.pages.select(idx) {
            self.view2.save_pages();
            self.apply_active_sidebar_page();
        }
        self.request_frame_ok()
    }

    pub(super) fn step_sidebar_page(&mut self, delta: isize) -> Result<()> {
        let n = self.view2.pages.pages.len();
        if n <= 1 {
            return Ok(());
        }
        let next = ((self.view2.pages.active as isize + delta).rem_euclid(n as isize)) as usize;
        self.switch_sidebar_page(next)
    }

    pub(super) fn add_sidebar_page_apply(&mut self, name: &str) {
        if self.view2.pages.add_page(name).is_some() {
            self.view2.save_pages();
            self.apply_active_sidebar_page();
        }
    }

    pub(super) fn rename_sidebar_page_apply(&mut self, idx: usize, name: &str) {
        if self.view2.pages.rename_page(idx, name) {
            self.view2.save_pages();
            self.rebuild_sidebar();
            let _ = self.paint_sidebar();
            self.dirty_chrome = true;
        }
    }

    pub(super) fn apply_active_sidebar_page(&mut self) {
        let pins = self.view2.pages.active_pins().to_vec();
        self.save_pins(pins);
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
        self.dirty_tabs = true;
        self.relayout()?;
        self.request_frame();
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
        self.request_frame_ok()
    }
}
