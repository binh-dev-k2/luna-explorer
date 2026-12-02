//! Luna's themed popup menu for custom command lists (sidebar items, Tags, column chooser).

use luna_render::{px_rect, Color};
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomItem {
    pub id: u32,
    pub label: &'static str,
    pub glyph: &'static str,
    pub checked: bool,
    pub enabled: bool,
    pub danger: bool,
}

impl CustomItem {
    pub fn action(id: u32, label: &'static str, glyph: &'static str) -> Self {
        Self {
            id,
            label,
            glyph,
            checked: false,
            enabled: true,
            danger: false,
        }
    }

    pub fn danger(id: u32, label: &'static str, glyph: &'static str) -> Self {
        Self {
            id,
            label,
            glyph,
            checked: false,
            enabled: true,
            danger: true,
        }
    }

    pub fn check(id: u32, label: &'static str, checked: bool) -> Self {
        Self {
            id,
            label,
            glyph: if checked { "\u{E73E}" } else { "" },
            checked,
            enabled: true,
            danger: false,
        }
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// `None` renders a horizontal separator.
pub type CustomEntry = Option<CustomItem>;

pub const WIDTH_DIP: f32 = 236.0;
const ROW_DIP: f32 = 32.0;
const SEP_DIP: f32 = 9.0;
const PAD_DIP: f32 = 5.0;

fn rows(items: &[CustomEntry], s: f32) -> Vec<(f32, f32)> {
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

pub fn size(items: &[CustomEntry], s: f32) -> (f32, f32) {
    let h = rows(items, s)
        .last()
        .map_or(PAD_DIP * 2.0 * s, |r| r.1 + PAD_DIP * s);
    (WIDTH_DIP * s, h)
}

fn is_selectable(entry: &CustomEntry) -> bool {
    entry.as_ref().is_some_and(|item| item.enabled)
}

pub fn hit(items: &[CustomEntry], s: f32, x: f32, y: f32) -> Option<usize> {
    if x < 0.0 || x >= WIDTH_DIP * s {
        return None;
    }
    rows(items, s)
        .iter()
        .position(|&(a, b)| y >= a && y < b)
        .filter(|&i| is_selectable(&items[i]))
}

pub fn step(items: &[CustomEntry], from: Option<usize>, down: bool) -> Option<usize> {
    let n = items.len();
    if n == 0 {
        return None;
    }
    let mut i = from.unwrap_or(if down { n - 1 } else { 0 });
    for _ in 0..n {
        i = if down { (i + 1) % n } else { (i + n - 1) % n };
        if is_selectable(&items[i]) {
            return Some(i);
        }
    }
    None
}

pub fn paint(p: &mut Painter, items: &[CustomEntry], hot: Option<usize>, w: f32, h: f32) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let bg = Color {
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
    for (i, (&(top, bottom), entry)) in rows(items, s).iter().zip(items).enumerate() {
        let Some(item) = entry else {
            let mid = ((top + bottom) / 2.0).round();
            p.fill(px_rect(12.0 * s, mid, w - 12.0 * s, mid + 1.0), pal.divider);
            continue;
        };
        if hot == Some(i) && item.enabled {
            p.fill_round(
                px_rect(4.0 * s, top, w - 4.0 * s, bottom),
                5.0 * s,
                pal.hover,
            );
        }
        let icon_color = if !item.enabled {
            pal.text_disabled
        } else if item.danger {
            pal.danger
        } else {
            pal.accent
        };
        let label_color = if item.enabled {
            pal.text
        } else {
            pal.text_disabled
        };
        if !item.glyph.is_empty() {
            p.text_raw(
                item.glyph,
                &fonts.icons,
                px_rect(10.0 * s, top, 36.0 * s, bottom),
                icon_color,
            );
        }
        p.text(
            item.label,
            &fonts.body,
            px_rect(42.0 * s, top, w - 12.0 * s, bottom),
            label_color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_menu_layout_hits_and_skips_disabled() {
        let items = vec![
            Some(CustomItem::action(1, "Open in new tab", "\u{E8A7}")),
            None,
            Some(CustomItem::check(2, "Name", true).with_enabled(false)),
            Some(CustomItem::danger(3, "Delete tag", "\u{E74D}")),
        ];
        let (w, h) = size(&items, 1.0);
        assert_eq!(w, WIDTH_DIP);
        assert_eq!(h, PAD_DIP * 2.0 + ROW_DIP * 3.0 + SEP_DIP);
        assert_eq!(hit(&items, 1.0, 20.0, PAD_DIP + 5.0), Some(0));
        assert_eq!(hit(&items, 1.0, 20.0, PAD_DIP + ROW_DIP + 2.0), None);
        assert_eq!(
            hit(&items, 1.0, 20.0, PAD_DIP + ROW_DIP + SEP_DIP + 5.0),
            None
        );
        assert_eq!(
            hit(&items, 1.0, 20.0, PAD_DIP + ROW_DIP * 2.0 + SEP_DIP + 5.0),
            Some(3)
        );
        assert_eq!(step(&items, None, true), Some(0));
        assert_eq!(step(&items, Some(0), true), Some(3));
        assert_eq!(step(&items, Some(3), false), Some(0));
    }
}
