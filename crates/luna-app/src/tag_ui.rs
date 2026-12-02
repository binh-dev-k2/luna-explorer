//! Pure geometry, hit testing, and Direct2D painting for the Tag Picker and Tag Editor popups.

use luna_core::tags::{TagDef, TagStore};
use luna_render::{px_rect, rgba, Color};
use luna_ui::theme::palette;
use luna_ui::Painter;

#[path = "tag_editor_ui.rs"]
mod editor;
pub(super) use editor::{
    editor_hit, editor_size, paint_editor, EditorHit, EditorMode, TagEditor, ED_INNER_W_DIP,
    ED_PAD_DIP,
};

pub(super) const POPUP_W_DIP: f32 = 236.0;
pub(super) const ROW_H_DIP: f32 = 30.0;
pub(super) const PAD_DIP: f32 = 6.0;
const DEL_W_DIP: f32 = 28.0;
const EDIT_W_DIP: f32 = 26.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PickerHit {
    Row(usize),
    Edit(usize),
    Delete(usize),
    NewTag,
}

pub(super) struct TagPopup {
    pub x: f32,
    pub y: f32,
    pub paths: Vec<String>,
    pub hover: Option<PickerHit>,
}

pub(super) fn color((r, g, b): (u8, u8, u8)) -> Color {
    rgba(r, g, b, 1.0)
}

pub(super) fn picker_size(n_defs: usize, s: f32) -> (f32, f32) {
    (
        (POPUP_W_DIP * s).round(),
        (((n_defs + 1) as f32 * ROW_H_DIP + 2.0 * PAD_DIP + 5.0) * s).round(),
    )
}

pub(super) fn picker_hit(p: &TagPopup, n_defs: usize, x: f32, y: f32, s: f32) -> Option<PickerHit> {
    let (w, h) = picker_size(n_defs, s);
    if x < p.x || x >= p.x + w || y < p.y || y >= p.y + h {
        return None;
    }
    let (lx, ly) = (x - p.x, y - p.y);
    let top0 = PAD_DIP * s;
    let rows_end = top0 + n_defs as f32 * ROW_H_DIP * s;
    if ly >= top0 && ly < rows_end {
        let idx = ((ly - top0) / (ROW_H_DIP * s)) as usize;
        if idx < n_defs {
            if lx >= w - (DEL_W_DIP + 4.0) * s {
                return Some(PickerHit::Delete(idx));
            }
            if lx >= w - (DEL_W_DIP + EDIT_W_DIP + 4.0) * s {
                return Some(PickerHit::Edit(idx));
            }
            return Some(PickerHit::Row(idx));
        }
    }
    let new_top = rows_end + 5.0 * s;
    if ly >= new_top && ly < new_top + ROW_H_DIP * s {
        return Some(PickerHit::NewTag);
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_picker(
    p: &mut Painter,
    pw: f32,
    ph: f32,
    s: f32,
    defs: &[TagDef],
    store: &TagStore,
    paths: &[String],
    hover: Option<PickerHit>,
) {
    let (pal, fonts) = (palette(), p.fonts);
    let bg = Color {
        a: 1.0,
        ..pal.overlay_bg
    };
    p.fill_round(px_rect(0.0, 0.0, pw, ph), 8.0 * s, bg);
    p.stroke_round(
        px_rect(0.5, 0.5, pw - 0.5, ph - 0.5),
        8.0 * s,
        pal.divider,
        1.0,
    );
    let del_x0 = pw - (DEL_W_DIP + 4.0) * s;
    let edit_x0 = pw - (DEL_W_DIP + EDIT_W_DIP + 4.0) * s;
    for (i, def) in defs.iter().enumerate() {
        let top = (PAD_DIP + i as f32 * ROW_H_DIP) * s;
        let bot = top + ROW_H_DIP * s;
        let row_hot = matches!(
            hover,
            Some(PickerHit::Row(hi) | PickerHit::Edit(hi) | PickerHit::Delete(hi)) if hi == i
        );
        if row_hot {
            p.fill_round(
                px_rect(4.0 * s, top + 1.0, edit_x0 - 2.0 * s, bot - 1.0),
                5.0 * s,
                pal.hover,
            );
        }
        let cy = (top + bot) / 2.0;
        p.fill_round(
            px_rect(14.0 * s, cy - 5.0 * s, 24.0 * s, cy + 5.0 * s),
            5.0 * s,
            color(def.rgb),
        );
        p.text(
            &def.name,
            &fonts.body,
            px_rect(32.0 * s, top, edit_x0 - 22.0 * s, bot),
            pal.text,
        );
        if !paths.is_empty() && paths.iter().all(|path| store.has(path, &def.id)) {
            p.text(
                "\u{E73E}",
                &fonts.icons,
                px_rect(edit_x0 - 22.0 * s, top, edit_x0 - 2.0 * s, bot),
                pal.accent,
            );
        }
        let er = px_rect(edit_x0, top + 2.0, del_x0 - 2.0, bot - 2.0);
        if hover == Some(PickerHit::Edit(i)) {
            p.fill_round(er, 4.0 * s, pal.hover);
        }
        p.text("\u{E70F}", &fonts.icons, er, pal.text_muted);
        let dr = px_rect(del_x0, top + 2.0, pw - 4.0 * s, bot - 2.0);
        if hover == Some(PickerHit::Delete(i)) {
            p.fill_round(dr, 4.0 * s, pal.hover);
        }
        p.text(
            "\u{E74D}",
            &fonts.icons,
            dr,
            if hover == Some(PickerHit::Delete(i)) {
                pal.danger
            } else {
                pal.text_muted
            },
        );
    }
    let div_y = (PAD_DIP + defs.len() as f32 * ROW_H_DIP + 2.0) * s;
    p.fill(
        px_rect(8.0 * s, div_y, pw - 8.0 * s, div_y + 1.0),
        pal.divider,
    );
    let (new_top, new_bot) = (div_y + 3.0 * s, div_y + 3.0 * s + ROW_H_DIP * s);
    if hover == Some(PickerHit::NewTag) {
        p.fill_round(
            px_rect(4.0 * s, new_top + 1.0, pw - 4.0 * s, new_bot - 1.0),
            5.0 * s,
            pal.hover,
        );
    }
    p.text(
        "\u{E710}",
        &fonts.icons,
        px_rect(10.0 * s, new_top, 30.0 * s, new_bot),
        pal.accent,
    );
    p.text(
        "New tag\u{2026}",
        &fonts.body,
        px_rect(32.0 * s, new_top, pw - 8.0 * s, new_bot),
        pal.text,
    );
}

#[cfg(test)]
mod tests {
    use super::{picker_hit, PickerHit, TagPopup};

    #[test]
    fn picker_hit_testing() {
        let pop = TagPopup {
            x: 10.0,
            y: 20.0,
            paths: vec![],
            hover: None,
        };
        assert_eq!(
            picker_hit(&pop, 2, 60.0, 35.0, 1.0),
            Some(PickerHit::Row(0))
        );
        assert_eq!(
            picker_hit(&pop, 2, 195.0, 35.0, 1.0),
            Some(PickerHit::Edit(0))
        );
        assert_eq!(
            picker_hit(&pop, 2, 225.0, 65.0, 1.0),
            Some(PickerHit::Delete(1))
        );
        assert_eq!(
            picker_hit(&pop, 2, 80.0, 96.0, 1.0),
            Some(PickerHit::NewTag)
        );
    }
}
