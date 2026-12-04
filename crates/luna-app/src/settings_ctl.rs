//! Settings card: open/close, hover, applying a choice and saving it.

use super::*;
use crate::display::{self, Display};
use crate::settings_panel::{self, Choice};

/// `VK_OEM_COMMA`: Ctrl+, opens settings like most desktop apps.
const VK_COMMA: u16 = 0xBC;

impl App {
    /// The shortcut reference or the settings card covers the window.
    pub(super) fn overlay_open(&self) -> bool {
        self.shortcuts_open || self.settings_open || self.launcher_open() || self.confirm_open()
    }

    pub(super) fn toggle_settings(&mut self) {
        let anim_on = luna_ui::motion::enabled();
        if !self.settings_open {
            self.settings_open = true;
            self.motion.settings_closing = false;
            self.motion.settings_t = if anim_on { 0.05 } else { 1.0 };
            self.sync_settings_springs(true);
        } else if anim_on && !self.motion.settings_closing {
            self.motion.settings_closing = true;
        } else {
            self.settings_open = false;
            self.motion.settings_closing = false;
            self.motion.settings_t = 0.0;
        }
        self.shortcuts_open = false;
        self.settings_hot = None;
        self.last_tick = None;
        self.dirty_chrome = true;
    }

    /// Keys for the card. `None` = not handled here.
    pub(super) fn settings_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool) -> Option<Result<bool>> {
        let comma = ctrl && vk.0 == VK_COMMA;
        if !self.settings_open && !comma {
            return None;
        }
        if comma || vk == VK_ESCAPE {
            self.toggle_settings();
            return Some(self.render().map(|()| true));
        }
        // Everything else is swallowed while the card is open.
        Some(Ok(true))
    }

    pub(super) fn settings_click(&mut self, x: f32, y: f32) -> Result<()> {
        let (w, h, s) = self.overlay_size();
        let d = display::opts();
        match settings_panel::hit(w, h, s, self.settings_tab, &d, x, y) {
            Some(Choice::Close) => self.toggle_settings(),
            Some(Choice::Tab(t)) => {
                if t != self.settings_tab {
                    let old_i = crate::settings_panel::TABS
                        .iter()
                        .position(|&x| x == self.settings_tab)
                        .unwrap_or(0);
                    let new_i = crate::settings_panel::TABS
                        .iter()
                        .position(|&x| x == t)
                        .unwrap_or(0);
                    let dir = if new_i > old_i { 1.0 } else { -1.0 };
                    self.settings_tab = t;
                    self.settings_hot = None;
                    if luna_ui::motion::enabled() {
                        self.motion.settings_tab_slide = dir * 24.0 * s;
                        let cy = self.settings_tab_center_y(t);
                        self.motion.settings_nav_y.set_target(cy);
                        self.last_tick = None;
                    }
                    self.dirty_chrome = true;
                }
            }
            Some(choice) => {
                return self.apply_choice(choice);
            }
            None => return Ok(()),
        }
        self.render()
    }

    pub(super) fn settings_hover(&mut self, x: f32, y: f32) -> Result<()> {
        let (w, h, s) = self.overlay_size();
        let (cx0, cy0, cx1, cy1) = settings_panel::card_rect(w, h, s);
        let inside = x >= cx0 && x < cx1 && y >= cy0 && y < cy1;
        let d = display::opts();
        let hot = settings_panel::hit(w, h, s, self.settings_tab, &d, x, y).filter(|_| inside);
        if hot != self.settings_hot {
            self.settings_hot = hot;
            self.dirty_chrome = true;
            self.render()?;
        }
        Ok(())
    }

    pub(super) fn overlay_size(&self) -> (f32, f32, f32) {
        (
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
        )
    }

    /// Applies one choice everywhere it shows, then saves.
    pub(super) fn apply_choice(&mut self, choice: Choice) -> Result<()> {
        let old = display::opts();
        let mut d = old;
        match choice {
            Choice::Theme(m) => d.theme = m,
            Choice::Density(den) => d.density = den,
            Choice::VisualEffects(b) => d.visual_effects = b,
            Choice::SmoothAnimations(b) => d.smooth_animations = b,
            Choice::View(v) => d.view = v,
            Choice::Hidden(b) => d.hidden = b,
            Choice::Extensions(b) => d.extensions = b,
            Choice::Thumbnails(b) => d.thumbnails = b,
            Choice::ConfirmRecycle(b) => d.confirm_recycle = b,
            Choice::Language(l) => d.lang = l,
            Choice::SearchIndex(on) => {
                self.set_search_index(on);
                return self.render();
            }
            Choice::Autostart(on) => {
                self.set_autostart(on);
                return self.render();
            }
            Choice::DefaultFm(on) => {
                self.set_default_fm(on);
                return self.render();
            }
            Choice::RestoreExplorer => {
                self.restore_explorer();
                return self.render();
            }
            Choice::Install => {
                self.install_app();
                return self.render();
            }
            Choice::Updates => {
                self.update_clicked();
                return self.render();
            }
            Choice::ResetColumns => return self.reset_columns(),
            Choice::Tab(_) | Choice::Close => return Ok(()),
        }
        if d == old {
            return Ok(());
        }
        let snap = self.capture_density_snapshot();
        display::set(d);
        if let Err(e) = self.prefs.update(|s| d.store(s)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
        if d.density != old.density {
            self.apply_density_change(old.density, d.density, snap)?;
        }
        if d.theme != old.theme || d.visual_effects != old.visual_effects {
            palette::set_mode(d.theme);
            palette::set_effects(d.visual_effects);
            self.apply_theme();
        }
        if d.smooth_animations != old.smooth_animations {
            luna_ui::viewport::set_smooth_scroll(d.smooth_animations);
            luna_ui::motion::set_enabled(d.smooth_animations);
            if !d.smooth_animations {
                self.vp.jump_to(self.vp.target);
            }
        }
        self.sync_settings_springs(false);
        if d.lang != old.lang {
            crate::i18n::set_lang(d.lang);
            self.rebuild_sidebar();
        }
        if d.view != old.view {
            self.set_view(d.view);
        }
        if d.hidden != old.hidden {
            self.reload(None);
            let msg = if d.hidden {
                "Showing hidden files"
            } else {
                "Hiding hidden files"
            };
            self.flash = Some(msg.to_owned());
        }
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.render()?;
        if d.hidden != old.hidden && self.scene.split {
            // The other pane lists again with the new filter.
            self.focus_other()?;
            self.reload(None);
            self.focus_other()?;
        }
        self.refresh_other_pane()
    }

    fn capture_density_snapshot(&self) -> DensitySnapshot {
        let offset = self.vp.offset;
        let row_h = self.vp.row_h;
        let view_h = self.vp.height;
        let focus_vrow = self.sel.focus.and_then(|i| self.row_of(i));
        let focus_was_visible = focus_vrow.is_some_and(|r| {
            let rel_y = r as f32 * row_h - offset;
            rel_y + row_h > 0.0 && rel_y < view_h
        });
        DensitySnapshot {
            offset,
            row_h,
            view_h,
            focus_vrow,
            focus_was_visible,
        }
    }

    fn apply_density_change(
        &mut self,
        old_density: display::Density,
        new_density: display::Density,
        snap: DensitySnapshot,
    ) -> Result<()> {
        let old_m_row_h = crate::layout::row_height_px(old_density, self.scene.scale);
        let new_m_row_h = crate::layout::row_height_px(new_density, self.scene.scale);
        self.relayout()?;
        let new_row_h = self.row_height();
        self.vp.row_h = new_row_h;
        self.vp.count = self.virtual_rows();
        let next = crate::layout::preserved_scroll_offset(
            snap.offset,
            snap.row_h,
            new_row_h,
            snap.view_h,
            snap.focus_vrow,
        );
        self.vp.jump_to(next);
        if snap.focus_was_visible {
            if let Some(r) = snap.focus_vrow {
                self.vp.ensure_visible(r);
                self.vp.jump_to(self.vp.target);
            }
        }
        let list_h = self.scene.list_height();
        for col in &mut self.view2.miller.cols {
            let target = crate::layout::preserved_scroll_offset(
                col.scroll,
                old_m_row_h,
                new_m_row_h,
                snap.view_h,
                col.selected,
            );
            let max_s = (col.model.entries.len() as f32 * new_m_row_h - list_h).max(0.0);
            col.scroll = target.clamp(0.0, max_s);
        }
        self.sync_sidebar_spring();
        if self.motion.sidebar_y.initialized {
            self.motion.sidebar_y.snap(self.motion.sidebar_y.target);
        }
        Ok(())
    }

    /// Draws whichever overlay is open (or hides it).
    pub(super) fn paint_overlay(&mut self) -> Result<()> {
        if self.settings_open {
            // System state can change outside Luna; read it each time the card paints.
            let mut d = display::opts();
            d.default_fm = super::system_ctl::default_fm_on();
            d.installed = super::system_ctl::installed_here();
            d.autostart = super::system_ctl::autostart_on();
            display::set(d);
        }
        if self.paint_confirm()? {
            return Ok(());
        }
        if self.paint_launcher()? {
            return Ok(());
        }
        if self.settings_open {
            let (d, tab, hot) = (display::opts(), self.settings_tab, self.settings_hot);
            let anim = self.settings_anim_snapshot();
            let paint = |p: &mut luna_ui::Painter, w: f32, h: f32| {
                settings_panel::paint_animated(p, w, h, tab, &d, hot, &anim);
            };
            return self
                .scene
                .paint_overlay(&self.gpu, &self.fonts, Some(&paint));
        }
        if self.shortcuts_open {
            let paint = |p: &mut luna_ui::Painter, w: f32, h: f32| crate::shortcuts::paint(p, w, h);
            return self
                .scene
                .paint_overlay(&self.gpu, &self.fonts, Some(&paint));
        }
        self.scene.paint_overlay(&self.gpu, &self.fonts, None)
    }
}

struct DensitySnapshot {
    offset: f32,
    row_h: f32,
    view_h: f32,
    focus_vrow: Option<usize>,
    focus_was_visible: bool,
}

/// Startup: display preferences and theme from the settings file.
pub(super) fn apply_loaded(d: Display) {
    display::set(d);
    palette::set_mode(d.theme);
    palette::set_effects(d.visual_effects);
    luna_ui::viewport::set_smooth_scroll(d.smooth_animations);
    luna_ui::motion::set_enabled(d.smooth_animations);
    crate::i18n::set_lang(d.lang);
}
