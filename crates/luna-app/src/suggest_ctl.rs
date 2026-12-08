//! Address-bar suggestions: a dropdown of typed-path history and matching subfolders under
//! the bar. Up/Down pick, Enter or a click goes there, Esc hides the list.

use super::edit_path::suggestions;
use super::*;
use luna_render::px_rect;
use luna_ui::theme::palette;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_UP};

const ROW_DIP: f32 = 30.0;
const PAD_DIP: f32 = 6.0;

impl App {
    /// Popup rectangle in client pixels `(x, y, w, h)`, when there is something to show.
    fn suggest_rect(&self) -> Option<(f32, f32, f32, f32)> {
        if self.edit.suggest.is_empty() || self.edit.address_view().is_none() {
            return None;
        }
        let s = self.scene.scale;
        let (a, b) = crate::layout::address_bar_x(self.scene.width as f32, s);
        let h = (self.edit.suggest.len() as f32 * ROW_DIP + 2.0 * PAD_DIP) * s;
        let y = if self.scene.toolbar_bottom() {
            (self.scene.toolbar_y() as f32 - h + 4.0 * s).max(0.0)
        } else {
            (self.scene.toolbar_y() + self.scene.toolbar_row_h()) as f32 - 4.0 * s
        };
        Some((a, y, b - a, h))
    }

    /// Recomputes the list after the text changed.
    pub(super) fn refresh_suggestions(&mut self) {
        if !matches!(self.edit.active, Some((Target::Address, _))) {
            return;
        }
        let text = self
            .edit
            .active
            .as_ref()
            .map(|(_, f)| f.text().to_owned())
            .unwrap_or_default();
        let typed = if crate::display::opts().remember_history {
            self.prefs.typed.as_slice()
        } else {
            &[]
        };
        self.edit.suggest = if text.trim().is_empty() {
            Vec::new()
        } else {
            suggestions(&text, typed)
        };
        self.edit.pick = None;
    }

    /// Up/Down/Esc while the address bar is being edited. `None` = let the field handle it.
    pub(super) fn suggest_key(&mut self, vk: VIRTUAL_KEY) -> Option<Result<bool>> {
        if !matches!(self.edit.active, Some((Target::Address, _))) {
            return None;
        }
        match vk {
            VK_ESCAPE if !self.edit.suggest.is_empty() => {
                self.edit.suggest.clear();
                self.edit.pick = None;
                Some(self.edit_changed().map(|()| true))
            }
            VK_DOWN | VK_UP => {
                if self.edit.suggest.is_empty() {
                    // Down on an untouched bar lists the typed history.
                    if crate::display::opts().remember_history {
                        self.edit.suggest = suggestions("", &self.prefs.typed);
                    }
                    self.edit.pick = None;
                    return Some(self.edit_changed().map(|()| true));
                }
                let n = self.edit.suggest.len();
                let next = match (self.edit.pick, vk == VK_DOWN) {
                    (None, true) => 0,
                    (None, false) => n - 1,
                    (Some(i), true) => (i + 1) % n,
                    (Some(i), false) => (i + n - 1) % n,
                };
                self.edit.pick = Some(next);
                let text = self.edit.suggest[next].clone();
                if let Some((_, field)) = self.edit.active.as_mut() {
                    field.set_text(&text);
                }
                self.edit.complete = None;
                Some(self.edit_changed().map(|()| true))
            }
            _ => None,
        }
    }

    /// Suggestion row under a client point.
    pub(super) fn suggest_at(&self, x: f32, y: f32) -> Option<usize> {
        let (rx, ry, rw, rh) = self.suggest_rect()?;
        let s = self.scene.scale;
        if x < rx || x >= rx + rw || y < ry + PAD_DIP * s || y >= ry + rh - PAD_DIP * s {
            return None;
        }
        let i = ((y - ry - PAD_DIP * s) / (ROW_DIP * s)) as usize;
        (i < self.edit.suggest.len()).then_some(i)
    }

    /// Click on a suggestion: go there.
    pub(super) fn pick_suggestion(&mut self, i: usize) -> Result<()> {
        let Some(target) = self.edit.suggest.get(i).cloned() else {
            return Ok(());
        };
        self.end_edit()?;
        self.go_to_typed(&target);
        self.request_frame_ok()
    }

    /// Hover highlight in the list.
    pub(crate) fn suggest_hover(&mut self, x: f32, y: f32) -> Result<()> {
        if self.edit.suggest.is_empty() {
            return Ok(());
        }
        let hot = self.suggest_at(x, y);
        if hot.is_some() && hot != self.edit.pick {
            self.edit.pick = hot;
            self.paint_suggestions()?;
            self.request_frame();
        }
        Ok(())
    }

    /// Shows, updates or hides the dropdown.
    pub(super) fn paint_suggestions(&mut self) -> Result<()> {
        let rect = self.suggest_rect();
        let at = rect.map(|(x, y, w, h)| (x, y, w.ceil() as u32, h.ceil() as u32));
        let (items, pick) = (self.edit.suggest.clone(), self.edit.pick);
        let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
            let (s, pal, fonts) = (p.scale, palette(), p.fonts);
            let bg = luna_render::Color {
                a: 1.0,
                ..pal.overlay_bg
            };
            p.fill_round(px_rect(0.0, 0.0, w, h), 8.0 * s, bg);
            p.stroke_round(
                px_rect(0.5 * s, 0.5 * s, w - 0.5 * s, h - 0.5 * s),
                8.0 * s,
                pal.divider,
                1.0 * s,
            );
            for (i, item) in items.iter().enumerate() {
                let top = (PAD_DIP + i as f32 * ROW_DIP) * s;
                let r = px_rect(4.0 * s, top, w - 4.0 * s, top + ROW_DIP * s);
                if pick == Some(i) {
                    p.fill_round(r, 5.0 * s, pal.selected);
                }
                p.text(
                    "\u{E8B7}",
                    &fonts.icons,
                    px_rect(8.0 * s, top, 32.0 * s, top + ROW_DIP * s),
                    pal.accent,
                );
                p.text_raw(
                    item,
                    &fonts.body,
                    px_rect(38.0 * s, top, w - 12.0 * s, top + ROW_DIP * s),
                    pal.text,
                );
            }
        };
        self.scene.paint_popup(&self.gpu, &self.fonts, at, &paint)
    }
}
