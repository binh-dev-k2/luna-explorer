//! Toolbar and content header painting.

use super::view::local_hour;
use super::*;

impl App {
    pub(super) fn paint_toolbar(&mut self) -> Result<()> {
        let enabled = [
            self.history.can_back(),
            self.history.can_forward(),
            up_target(&self.model.path).is_some(),
            true,
        ];
        let cur = self.model.path.clone();
        self.scene.paint_toolbar(
            &self.gpu,
            &self.fonts,
            &cur,
            enabled,
            (self.model.filter(), self.search_active),
            self.hot,
            self.edit.address_view(),
        )
    }

    /// Home page, or the folder summary + column header.
    pub(super) fn paint_content_header(&mut self) -> Result<()> {
        if self.is_home() {
            let page = crate::scene::HomePage {
                cards: &self.home_cards,
                sections: &self.home_sections,
                hover: self.home_hover,
                greeting: home::greeting(local_hour()),
            };
            return self
                .scene
                .paint_home(&self.gpu, &self.fonts, &self.icons, &page);
        }
        let summary = self.summary();
        self.scene.paint_header(
            &self.gpu,
            &self.fonts,
            self.model.sort,
            self.model.descending,
            &summary,
            self.header_hot,
        )
    }

    /// Tracks which toolbar control / column header is under the pointer and repaints only
    /// that strip when it changes.
    pub(super) fn update_hot(&mut self, x: f32, y: f32) -> Result<()> {
        if self.drag_grab.is_some() {
            return Ok(());
        }
        let hit = if x >= 0.0 && y >= 0.0 {
            self.hit(x, y)
        } else {
            Hit::Nothing
        };
        let (button, crumb) = match hit {
            Hit::Button(b) => (Some(b), None),
            Hit::Crumb(i) => (None, Some(i)),
            _ => (None, None),
        };
        let header = match hit {
            Hit::Header(k) if !self.is_home() => Some(k),
            _ => None,
        };
        if button != self.hot.button || crumb != self.hot.crumb {
            self.hot = paint::Hot {
                button,
                crumb,
                pressed: false,
            };
            self.dirty_toolbar = true;
        }
        let status = match hit {
            Hit::ViewButton(v) => Some(v),
            _ => None,
        };
        let tab_hot = match hit {
            Hit::Tab(t) => Some(t),
            _ => None,
        };
        if tab_hot != self.tab_hot {
            self.tab_hot = tab_hot;
            self.dirty_tabs = true;
        }
        let split_hot = hit == Hit::SplitToggle;
        if split_hot != self.split_hot {
            self.split_hot = split_hot;
            self.dirty_status = true;
        }
        let preview_hot = hit == Hit::PreviewToggle;
        if preview_hot != self.preview_hot {
            self.preview_hot = preview_hot;
            self.dirty_status = true;
        }
        if status != self.status_hot {
            self.status_hot = status;
            self.dirty_status = true;
        }
        if header != self.header_hot {
            self.header_hot = header;
            self.dirty_header = true;
        }
        if self.dirty_toolbar || self.dirty_header || self.dirty_status || self.dirty_tabs {
            self.render()?;
        }
        Ok(())
    }

    /// Home card under a window point (only while Home is shown).
    pub(super) fn home_hit(&self, x: f32, y: f32) -> Option<usize> {
        if !self.is_home() {
            return None;
        }
        let (lx, ly) = (
            x - self.scene.list_x() as f32,
            y - self.scene.toolbar_h() as f32,
        );
        if lx < 0.0 || ly < 0.0 {
            return None;
        }
        home::hit(&self.home_cards, lx, ly)
    }

    pub(super) fn status(&self) -> String {
        let n = self.model.entries.len();
        if self.is_home() {
            return format!("{} drives", self.drives.len());
        }
        match &self.model.state {
            LoadState::Loading => format!("Loading\u{2026} {n}"),
            LoadState::Ready if self.flash.is_some() => self.flash.clone().unwrap_or_default(),
            LoadState::Ready if !self.model.filter().is_empty() => {
                format!("{n} of {} items match", self.model.total())
            }
            LoadState::Ready if self.sel.count() > 0 => {
                format!("{} of {n} selected", self.sel.count())
            }
            LoadState::Ready if n == 1 => "1 item".to_owned(),
            LoadState::Ready => format!("{n} items"),
            LoadState::Failed(_) => String::new(),
        }
    }

    pub(super) fn notice(&self) -> Option<String> {
        if self.is_home() {
            return None;
        }
        match &self.model.state {
            LoadState::Failed(msg) => Some(msg.clone()),
            LoadState::Loading if self.model.entries.is_empty() => {
                Some("Loading\u{2026}".to_owned())
            }
            LoadState::Ready
                if self.model.entries.is_empty() && !self.model.filter().is_empty() =>
            {
                Some(format!(
                    "No items match \u{201C}{}\u{201D}",
                    self.model.filter()
                ))
            }
            LoadState::Ready if self.model.entries.is_empty() => {
                Some("This folder is empty".to_owned())
            }
            _ => None,
        }
    }

    pub(super) fn press(&mut self, button: Button) {
        let cur = self.model.path.clone();
        match button {
            Button::Back => {
                if let Some(p) = self.history.go_back(cur) {
                    self.navigate(p, false);
                }
            }
            Button::Forward => {
                if let Some(p) = self.history.go_forward(cur) {
                    self.navigate(p, false);
                }
            }
            Button::Up => {
                if let Some(p) = up_target(&cur) {
                    self.navigate(p, true);
                }
            }
            Button::Refresh => self.navigate(cur, false),
            Button::Help => self.toggle_shortcuts(),
            Button::Theme => {
                palette::set_mode(palette::mode().next());
                self.apply_theme();
                self.flash = Some(palette::mode().label().to_owned());
                // Errors only leave the background pane with old colours until its next paint.
                let _ = self.render().and_then(|()| self.refresh_other_pane());
            }
        }
    }

    /// F1 / toolbar help button.
    pub(super) fn toggle_shortcuts(&mut self) {
        self.shortcuts_open = !self.shortcuts_open;
        self.dirty_chrome = true;
    }
}

/// Up from a folder goes to its parent; up from a drive or share root goes to Home.
fn up_target(cur: &str) -> Option<String> {
    if cur == HOME {
        return None;
    }
    path::parent(cur).or_else(|| Some(HOME.to_owned()))
}
