//! Pointer movement: scrollbar dragging, hover tracking and drag start.

use super::*;

impl App {
    pub(super) fn drag_to(&mut self, thumb_top: f32) {
        let (h, _) = thumb_geometry(&self.vp, 32.0 * self.scene.scale);
        let track = (self.vp.height - h).max(1.0);
        self.vp
            .jump_to((thumb_top / track).clamp(0.0, 1.0) * self.vp.max_offset());
        self.note_scroll_changed();
    }

    pub(super) fn on_mouse_move(&mut self, x: f32, y: f32) -> Result<()> {
        if self.drag.mtp_drag.is_some() {
            let (_, row) = self.drop_destination(x, y)?;
            self.set_drop_row(row)?;
            return Ok(());
        }
        if self.maybe_start_drag(x, y) {
            return Ok(());
        }
        self.update_hot(x, y)?;
        if self.is_home() {
            let hover = self.home_hit(x, y);
            if hover != self.home_hover {
                self.home_hover = hover;
                // Only the Home surface changes on hover.
                self.dirty_header = true;
                self.request_frame();
            }
        }
        let top = self.scene.list_top() as f32;
        if let Some(grab) = self.drag_grab {
            self.drag_to(y - top - grab);
            return self.request_frame_ok();
        }
        let side = self.sidebar_hit(x, y);
        if side != self.side_hover {
            self.side_hover = side;
            self.paint_sidebar()?;
            self.request_frame();
        }
        if self.miller_hover(x, y)? {
            return Ok(());
        }
        let in_list = x >= 0.0 && matches!(self.hit(x, y), Hit::List);
        let row = if in_list {
            self.item_at(x, y - top)
        } else {
            None
        };
        if row == self.hover {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.hover, row);
        let rows: Vec<usize> = [old, row].into_iter().flatten().collect();
        self.queue_row_repaint(&rows);
        Ok(())
    }
}
