//! Layout, hit-testing, keyboard navigation, and painting for `ctxmenu`.

use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

use super::{Act, Context, Entry};

pub const WIDTH_DIP: f32 = 270.0;
pub(super) const ROW_DIP: f32 = 32.0;
pub(super) const SEP_DIP: f32 = 9.0;
pub(super) const PAD_DIP: f32 = 5.0;

/// `(top, bottom)` of each entry inside the menu.
pub fn rows(items: &[Entry], s: f32) -> Vec<(f32, f32)> {
    let mut y = PAD_DIP * s;
    items
        .iter()
        .map(|e| {
            let h = if e.is_some() { ROW_DIP } else { SEP_DIP } * s;
            let r = (y, y + h);
            y += h;
            r
        })
        .collect()
}

/// Menu size in pixels.
pub fn size(items: &[Entry], s: f32) -> (f32, f32) {
    let h = rows(items, s).last().map_or(0.0, |r| r.1) + PAD_DIP * s;
    (WIDTH_DIP * s, h)
}

/// Top-left that keeps a `w` x `h` menu opened at `(x, y)` inside the window (flips up/left).
pub fn place(x: f32, y: f32, w: f32, h: f32, win_w: f32, win_h: f32) -> (f32, f32) {
    let px = if x + w > win_w { (x - w).max(0.0) } else { x };
    let py = if y + h > win_h { (y - h).max(0.0) } else { y };
    (px, py)
}

/// Entry under a point relative to the menu's top-left (separators don't count).
pub fn hit(items: &[Entry], s: f32, x: f32, y: f32) -> Option<usize> {
    if x < 0.0 || x >= WIDTH_DIP * s {
        return None;
    }
    rows(items, s)
        .iter()
        .position(|&(a, b)| y >= a && y < b)
        .filter(|&i| items[i].is_some())
}

/// Next selectable entry from `from` going down (`step = 1`) or up (`step = -1`).
pub fn step(items: &[Entry], from: Option<usize>, down: bool) -> Option<usize> {
    let n = items.len();
    if n == 0 {
        return None;
    }
    let mut i = from.unwrap_or(if down { n - 1 } else { 0 });
    for _ in 0..n {
        i = if down { (i + 1) % n } else { (i + n - 1) % n };
        if items[i].is_some() {
            return Some(i);
        }
    }
    None
}

pub fn paint_panel(
    p: &mut Painter,
    items: &[Entry],
    hot: Option<usize>,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let bg = luna_render::Color {
        a: 1.0,
        ..pal.overlay_bg
    };
    p.fill_round(px_rect(ox, oy, ox + w, oy + h), 8.0 * s, bg);
    p.stroke_round(
        px_rect(
            ox + 0.5 * s,
            oy + 0.5 * s,
            ox + w - 0.5 * s,
            oy + h - 0.5 * s,
        ),
        8.0 * s,
        pal.divider,
        1.0 * s,
    );
    for (i, (&(top, bottom), entry)) in rows(items, s).iter().zip(items).enumerate() {
        let Some(act) = entry else {
            let mid = oy + ((top + bottom) / 2.0).round();
            p.fill(
                px_rect(ox + 12.0 * s, mid, ox + w - 12.0 * s, mid + 1.0),
                pal.divider,
            );
            continue;
        };
        if hot == Some(i) {
            p.fill_round(
                px_rect(ox + 4.0 * s, oy + top, ox + w - 4.0 * s, oy + bottom),
                5.0 * s,
                pal.hover,
            );
        }
        let color = if matches!(
            *act,
            Act::Delete | Act::DeletePermanent | Act::EmptyRecycleBin
        ) {
            pal.danger
        } else {
            pal.accent
        };
        p.text(
            act.glyph(),
            &fonts.icons,
            px_rect(ox + 10.0 * s, oy + top, ox + 36.0 * s, oy + bottom),
            color,
        );
        let right_lim = if act.has_sub() {
            p.text_raw(
                "\u{E76C}",
                &fonts.icons,
                px_rect(ox + w - 26.0 * s, oy + top, ox + w - 8.0 * s, oy + bottom),
                pal.text_muted,
            );
            ox + w - 28.0 * s
        } else {
            ox + w - 12.0 * s
        };
        p.text(
            act.label(),
            &fonts.body,
            px_rect(ox + 42.0 * s, oy + top, right_lim, oy + bottom),
            pal.text,
        );
        if !act.keys().is_empty() {
            p.text_raw(
                act.keys(),
                &fonts.body_right,
                px_rect(ox + 42.0 * s, oy + top, right_lim - 2.0 * s, oy + bottom),
                pal.text_muted,
            );
        }
    }
}

pub fn search_entries(c: &Context) -> Vec<Entry> {
    if c.background {
        return vec![
            Some(Act::CopyAllPaths),
            Some(Act::ExportResults),
            None,
            Some(Act::Refresh),
        ];
    }
    let mut v = vec![Some(Act::Open)];
    if c.items == 1 {
        v.push(Some(Act::OpenContaining));
        v.push(Some(Act::OpenNewTab));
    }
    v.extend([
        None,
        Some(Act::HideResult),
        None,
        Some(Act::Cut),
        Some(Act::Copy),
    ]);
    if c.quick_actions {
        v.extend([
            Some(Act::CopyPath),
            Some(Act::CopyAllPaths),
            Some(Act::ExportResults),
        ]);
    }
    v.extend([None, Some(Act::Properties)]);
    v
}

pub fn mtp_entries(c: &Context) -> Vec<Entry> {
    if c.background {
        let mut v = Vec::new();
        if c.can_paste {
            v.push(Some(Act::Paste));
        }
        v.extend([Some(Act::NewFolder), Some(Act::Refresh)]);
        return v;
    }
    let mut v = vec![Some(Act::Open)];
    if c.folder && c.items == 1 {
        v.push(Some(Act::OpenNewTab));
    }
    v.extend([None, Some(Act::Copy)]);
    if c.items == 1 {
        v.push(Some(Act::Rename));
    }
    v.push(Some(Act::Delete));
    if c.quick_actions && c.items == 1 {
        v.extend([None, Some(Act::CopyName)]);
    }
    v
}
