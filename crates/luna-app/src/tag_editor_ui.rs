//! Geometry, hit testing, and Direct2D painting for the Tag Editor popup.

use super::color;
use crate::paint;
use crate::textfield::{FieldView, TextField};
use luna_core::tags::PALETTE;
use luna_render::{px_rect, Color};
use luna_ui::theme::palette;
use luna_ui::Painter;

pub(in crate::app) const ED_W_DIP: f32 = 276.0;
pub(in crate::app) const ED_H_DIP: f32 = 152.0;
pub(in crate::app) const ED_PAD_DIP: f32 = 14.0;
pub(in crate::app) const ED_INNER_W_DIP: f32 = ED_W_DIP - 2.0 * ED_PAD_DIP;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum EditorMode {
    Create { assign_paths: Vec<String> },
    Edit { id: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum EditorHit {
    Input,
    Swatch(usize),
    Save,
    Cancel,
    Delete,
}

pub(in crate::app) struct TagEditor {
    pub x: f32,
    pub y: f32,
    pub mode: EditorMode,
    pub field: TextField,
    pub rgb: (u8, u8, u8),
    pub hover: Option<EditorHit>,
}

pub(in crate::app) fn editor_size(s: f32) -> (f32, f32) {
    ((ED_W_DIP * s).round(), (ED_H_DIP * s).round())
}

pub(in crate::app) fn editor_hit(ed: &TagEditor, x: f32, y: f32, s: f32) -> Option<EditorHit> {
    let (w, h) = editor_size(s);
    if x < ed.x || x >= ed.x + w || y < ed.y || y >= ed.y + h {
        return None;
    }
    let (lx, ly) = (x - ed.x, y - ed.y);
    if lx >= 14.0 * s && lx < 262.0 * s && ly >= 36.0 * s && ly < 66.0 * s {
        return Some(EditorHit::Input);
    }
    if ly >= 74.0 * s && ly < 98.0 * s {
        for i in 0..PALETTE.len() {
            let cx = (14.0 + 11.5 + i as f32 * 25.0) * s;
            if (lx - cx).abs() <= 11.5 * s {
                return Some(EditorHit::Swatch(i));
            }
        }
    }
    if ly >= 108.0 * s && ly < 138.0 * s {
        if matches!(ed.mode, EditorMode::Edit { .. }) && lx >= 14.0 * s && lx < 82.0 * s {
            return Some(EditorHit::Delete);
        }
        if lx >= 118.0 * s && lx < 186.0 * s {
            return Some(EditorHit::Cancel);
        }
        if lx >= 194.0 * s && lx < 262.0 * s {
            return Some(EditorHit::Save);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub(in crate::app) fn paint_editor(
    p: &mut Painter,
    pw: f32,
    ph: f32,
    s: f32,
    fv: &FieldView,
    is_edit: bool,
    can_save: bool,
    rgb: (u8, u8, u8),
    hover: Option<EditorHit>,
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
    let title = if is_edit { "Edit tag" } else { "New tag" };
    p.text(
        title,
        &fonts.header,
        px_rect(14.0 * s, 10.0 * s, 262.0 * s, 30.0 * s),
        pal.text,
    );
    paint::field(p, px_rect(14.0 * s, 36.0 * s, 262.0 * s, 66.0 * s), fv);
    let (cy, r) = (86.0 * s, 8.0 * s);
    for (i, &c) in PALETTE.iter().enumerate() {
        let cx = (14.0 + 11.5 + i as f32 * 25.0) * s;
        p.fill_round(px_rect(cx - r, cy - r, cx + r, cy + r), r, color(c));
        if c == rgb || hover == Some(EditorHit::Swatch(i)) {
            let rr = r + 2.5 * s;
            let (stroke, width) = if c == rgb {
                (pal.text, 2.0 * s)
            } else {
                (pal.text_muted, 1.5 * s)
            };
            p.stroke_round(
                px_rect(cx - rr, cy - rr, cx + rr, cy + rr),
                rr,
                stroke,
                width,
            );
        }
    }
    let btn = |left: f32, right: f32| px_rect(left * s, 108.0 * s, right * s, 138.0 * s);
    if is_edit {
        let dr = btn(14.0, 82.0);
        if hover == Some(EditorHit::Delete) {
            p.fill_round(dr, 5.0 * s, pal.hover);
        }
        p.text("Delete", &fonts.header_center, dr, pal.danger);
    }
    let cr = btn(118.0, 186.0);
    let cbg = if hover == Some(EditorHit::Cancel) {
        pal.card_hover
    } else {
        pal.card
    };
    p.fill_round(cr, 5.0 * s, cbg);
    p.stroke_round(cr, 5.0 * s, pal.divider, 1.0 * s);
    p.text("Cancel", &fonts.header_center, cr, pal.text);
    let sr = btn(194.0, 262.0);
    let sbg = match (can_save, hover == Some(EditorHit::Save)) {
        (true, true) => Color {
            a: 0.42,
            ..pal.accent
        },
        (true, false) => pal.selected,
        (false, _) => pal.card,
    };
    let sbd = if can_save { pal.accent } else { pal.divider };
    p.fill_round(sr, 5.0 * s, sbg);
    p.stroke_round(sr, 5.0 * s, sbd, 1.0 * s);
    let stxt = if can_save {
        pal.text
    } else {
        pal.text_disabled
    };
    p.text("Save", &fonts.header_center, sr, stxt);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_hit_testing() {
        let create = TagEditor {
            x: 100.0,
            y: 100.0,
            mode: EditorMode::Create {
                assign_paths: vec![],
            },
            field: TextField::new("Work"),
            rgb: PALETTE[0],
            hover: None,
        };
        assert_eq!(
            editor_hit(&create, 150.0, 150.0, 1.0),
            Some(EditorHit::Input)
        );
        assert_eq!(
            editor_hit(&create, 125.5, 186.0, 1.0),
            Some(EditorHit::Swatch(0))
        );
        assert_eq!(
            editor_hit(&create, 225.5, 186.0, 1.0),
            Some(EditorHit::Swatch(4))
        );
        assert_eq!(editor_hit(&create, 148.0, 223.0, 1.0), None);
        assert_eq!(
            editor_hit(&create, 252.0, 223.0, 1.0),
            Some(EditorHit::Cancel)
        );
        assert_eq!(
            editor_hit(&create, 328.0, 223.0, 1.0),
            Some(EditorHit::Save)
        );

        let edit = TagEditor {
            mode: EditorMode::Edit { id: "t1".into() },
            ..create
        };
        assert_eq!(
            editor_hit(&edit, 148.0, 223.0, 1.0),
            Some(EditorHit::Delete)
        );
    }
}
