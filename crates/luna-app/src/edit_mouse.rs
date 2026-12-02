//! Mouse in the text field: click to place the caret, drag to select, double-click a word.

use super::*;

impl App {
    /// Client x where the field's text starts (before horizontal scrolling).
    fn field_origin(&self) -> Option<f32> {
        let s = self.scene.scale;
        let pad = paint::FIELD_PAD_DIP * s;
        let list_x = self.scene.list_x() as f32;
        match &self.edit.active {
            None => None,
            Some((Target::Address, _)) => {
                Some(crate::layout::address_bar_x(self.scene.width as f32, s).0 + pad)
            }
            Some((Target::Rename { index, .. }, _)) => Some(match self.view {
                crate::layout::View::Details | crate::layout::View::Columns => {
                    let c = crate::layout::columns(self.scene.list_w() as f32, s);
                    list_x + c.name.0 - 6.0 * s + pad
                }
                crate::layout::View::Grid => {
                    let g = self.grid();
                    let col = index % g.cols.max(1);
                    list_x + g.left + col as f32 * g.tile_w + 4.0 * s + pad
                }
            }),
        }
    }

    /// Char index under client x in the active field.
    fn field_index(&self, x: f32) -> Option<usize> {
        let origin = self.field_origin()?;
        let (_, field) = self.edit.active.as_ref()?;
        let (dwrite, font) = (&self.gpu.dwrite, &self.fonts.body);
        let local = x - origin + self.edit.view.shift;
        Some(field.index_at(local, |t| measure(dwrite, font, t).unwrap_or(0.0)))
    }

    /// Click inside the field: place the caret (double-click selects a word) and start a drag.
    pub(super) fn field_press(&mut self, x: f32, double: bool) -> Result<()> {
        let Some(i) = self.field_index(x) else {
            return Ok(());
        };
        if let Some((_, field)) = self.edit.active.as_mut() {
            if double {
                let (a, b) = field.word_at(i);
                field.select(a, b);
            } else {
                field.select(i, i);
                self.edit.dragging = true;
                // SAFETY: Capture the mouse so the selection follows it outside the field.
                unsafe { SetCapture(self.hwnd) };
            }
        }
        self.edit.complete = None;
        self.edit_changed()
    }

    /// Mouse move while selecting text. Returns `false` when no text drag is active.
    pub(crate) fn field_drag(&mut self, x: f32) -> Result<bool> {
        if !self.edit.dragging {
            return Ok(false);
        }
        if let Some(i) = self.field_index(x) {
            if let Some((_, field)) = self.edit.active.as_mut() {
                field.drag_to(i);
            }
            self.edit_changed()?;
        }
        Ok(true)
    }

    /// Mouse up after selecting text.
    pub(crate) fn end_field_drag(&mut self) -> bool {
        if !std::mem::take(&mut self.edit.dragging) {
            return false;
        }
        // SAFETY: Releasing our own capture.
        let _ = unsafe { ReleaseCapture() };
        true
    }
}
