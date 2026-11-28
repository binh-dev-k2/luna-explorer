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
        self.scene
            .paint_toolbar(&self.gpu, &self.fonts, &cur, enabled, "", self.hot)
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
        if status != self.status_hot {
            self.status_hot = status;
            self.dirty_status = true;
        }
        if header != self.header_hot {
            self.header_hot = header;
            self.dirty_header = true;
        }
        if self.dirty_toolbar || self.dirty_header || self.dirty_status {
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
            x - self.scene.sidebar_w as f32,
            y - self.scene.toolbar_h() as f32,
        );
        if lx < 0.0 || ly < 0.0 {
            return None;
        }
        home::hit(&self.home_cards, lx, ly)
    }
}
