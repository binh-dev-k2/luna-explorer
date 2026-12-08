//! Interactive mouse, scroll, keyboard, character & media-timer handlers for the Preview Pane.

use super::super::*;

impl App {
    pub(in crate::app) fn on_media_timer(&mut self) {
        let Some(ref mut pl) = self.media_player else {
            return;
        };
        if pl.tick() {
            self.dirty_preview = true;
            self.request_frame();
        }
    }

    pub(in crate::app) fn preview_click(&mut self, x: f32, y: f32) -> Result<()> {
        self.preview_ui.focused = true;
        if self.scene.preview_w == 0 {
            return Ok(());
        }
        let px = x - (self.scene.width - self.scene.preview_w) as f32;
        let py = y - self.scene.content_top() as f32;
        let Some(act) = self.preview_ui.hit_test(px, py) else {
            self.preview_ui.hex_editing = false;
            return Ok(());
        };
        let res = crate::preview_interact::execute_action(
            self.hwnd,
            WM_PREVIEW,
            &mut self.preview_ui,
            &self.preview,
            self.media_player.as_mut(),
            &act,
            px,
        );
        if res.reload_hex {
            self.update_preview_inner(true);
            return self.request_frame_ok();
        }
        if res.dirty {
            self.dirty_preview = true;
            self.request_frame();
        }
        Ok(())
    }

    pub(in crate::app) fn preview_move(&mut self, x: f32, y: f32) -> bool {
        if self.scene.preview_w == 0 {
            return false;
        }
        let px = x - (self.scene.width - self.scene.preview_w) as f32;
        let py = y - self.scene.content_top() as f32;
        if self.preview_ui.seeking || self.preview_ui.vol_dragging {
            crate::preview_interact::apply_bar_drag(
                &self.preview_ui,
                self.media_player.as_mut(),
                self.preview_ui.seeking,
                px,
            );
            self.dirty_preview = true;
            self.request_frame();
            return true;
        }
        let next = if x >= (self.scene.width - self.scene.preview_w) as f32
            && y >= self.scene.content_top() as f32
            && y < self.scene.status_y() as f32
        {
            self.preview_ui.hit_test(px, py)
        } else {
            None
        };
        if next != self.preview_ui.hot {
            self.preview_ui.hot = next;
            self.dirty_preview = true;
            self.request_frame();
        }
        false
    }

    pub(in crate::app) fn preview_wheel(&mut self, x: f32, y: f32, delta: i16) -> bool {
        if self.scene.preview_w == 0 {
            return false;
        }
        if x < (self.scene.width - self.scene.preview_w) as f32
            || y < self.scene.content_top() as f32
            || y >= self.scene.status_y() as f32
        {
            return false;
        }
        let dy = -(f32::from(delta) / 120.0) * 48.0 * self.scene.scale;
        if let luna_core::preview::Preview::Hex(ref hp) = self.preview {
            let rows = -((f32::from(delta) / 120.0) * 4.0).round() as i64;
            crate::preview_interact::step_hex_window(
                &mut self.preview_ui,
                &hp.path,
                hp.file_size,
                rows * 16,
            );
            self.dirty_preview = true;
            self.request_frame();
            return true;
        }
        if self.preview_ui.scroll_by(dy) {
            self.dirty_preview = true;
            self.request_frame();
        }
        true
    }

    pub(in crate::app) fn preview_key(&mut self, vk: VIRTUAL_KEY) -> bool {
        if !self.preview_ui.focused || self.scene.preview_w == 0 {
            return false;
        }
        if let Some(ref mut pl) = self.media_player {
            if vk == VK_SPACE {
                pl.toggle_play();
                self.dirty_preview = true;
                self.request_frame();
                return true;
            }
            if vk == VK_LEFT {
                pl.seek_rel(-5.0);
                self.dirty_preview = true;
                self.request_frame();
                return true;
            }
            if vk == VK_RIGHT {
                pl.seek_rel(5.0);
                self.dirty_preview = true;
                self.request_frame();
                return true;
            }
        }
        false
    }

    pub(in crate::app) fn preview_char(&mut self, ch: char) -> bool {
        if !self.preview_ui.hex_editing {
            return false;
        }
        if let luna_core::preview::Preview::Hex(ref hp) = self.preview {
            if crate::preview_interact::apply_hex_char(
                &mut self.preview_ui,
                ch,
                &hp.path,
                hp.file_size,
            ) {
                self.dirty_preview = true;
                self.request_frame();
                return true;
            }
        }
        false
    }
}
