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
        self.settings_open = !self.settings_open;
        self.shortcuts_open = false;
        self.settings_hot = None;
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
        match settings_panel::hit(w, h, s, x, y) {
            Some(Choice::Close) => self.toggle_settings(),
            Some(choice) => self.apply_choice(choice)?,
            None => return Ok(()),
        }
        self.render()
    }

    pub(super) fn settings_hover(&mut self, x: f32, y: f32) -> Result<()> {
        let (w, h, s) = self.overlay_size();
        let (cx0, cy0, cx1, cy1) = settings_panel::card_rect(w, h, s);
        let inside = x >= cx0 && x < cx1 && y >= cy0 && y < cy1;
        let hot = settings_panel::hit(w, h, s, x, y).filter(|_| inside);
        if hot != self.settings_hot {
            self.settings_hot = hot;
            self.dirty_chrome = true;
            self.render()?;
        }
        Ok(())
    }

    fn overlay_size(&self) -> (f32, f32, f32) {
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
            Choice::View(v) => d.view = v,
            Choice::Hidden(b) => d.hidden = b,
            Choice::Extensions(b) => d.extensions = b,
            Choice::Thumbnails(b) => d.thumbnails = b,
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
            Choice::Close => return Ok(()),
        }
        if d == old {
            return Ok(());
        }
        display::set(d);
        if let Err(e) = self.prefs.update(|s| d.store(s)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
        if d.theme != old.theme {
            palette::set_mode(d.theme);
            self.apply_theme();
        }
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
            let (d, hot) = (display::opts(), self.settings_hot);
            let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
                settings_panel::paint(p, w, h, &d, hot);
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

/// Startup: display preferences and theme from the settings file.
pub(super) fn apply_loaded(d: Display) {
    display::set(d);
    palette::set_mode(d.theme);
    crate::i18n::set_lang(d.lang);
}
