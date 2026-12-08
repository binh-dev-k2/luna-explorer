//! Luna's themed popup menu for custom command lists (sidebar items, Tags, column chooser).

use std::borrow::Cow;

use luna_render::{px_rect, Color};
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Debug)]
pub enum CustomAction {
    Columns,
    SearchScope,
    SidebarRecycle {
        path: String,
    },
    SidebarNetwork,
    SidebarHome {
        path: String,
    },
    SidebarTag {
        path: String,
        tag_id: String,
        client_y: f32,
    },
    SidebarFolder {
        path: String,
    },
    SidebarPin {
        path: String,
        pos: usize,
    },
    SidebarFavorite {
        path: String,
    },
    TagsHeading {
        client_y: f32,
    },
    QuickAccessHeading,
    SidebarDrive {
        root: String,
        kind: luna_core::places::DriveKind,
    },
    TerminalMenu {
        dir: String,
    },
    TortoiseGit {
        target: String,
    },
    PinToPage {
        path: String,
    },
    MergeTag {
        source_id: String,
    },
    LauncherItem {
        path: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomItem {
    pub id: u32,
    pub label: Cow<'static, str>,
    pub glyph: &'static str,
    pub checked: bool,
    pub enabled: bool,
    pub danger: bool,
    pub has_sub: bool,
}

impl CustomItem {
    pub fn action(id: u32, label: impl Into<Cow<'static, str>>, glyph: &'static str) -> Self {
        Self {
            id,
            label: label.into(),
            glyph,
            checked: false,
            enabled: true,
            danger: false,
            has_sub: false,
        }
    }

    pub fn danger(id: u32, label: impl Into<Cow<'static, str>>, glyph: &'static str) -> Self {
        Self {
            id,
            label: label.into(),
            glyph,
            checked: false,
            enabled: true,
            danger: true,
            has_sub: false,
        }
    }

    pub fn check(id: u32, label: impl Into<Cow<'static, str>>, checked: bool) -> Self {
        Self {
            id,
            label: label.into(),
            glyph: if checked { "\u{E73E}" } else { "" },
            checked,
            enabled: true,
            danger: false,
            has_sub: false,
        }
    }

    pub fn submenu(id: u32, label: impl Into<Cow<'static, str>>, glyph: &'static str) -> Self {
        Self {
            has_sub: true,
            ..Self::action(id, label, glyph)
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

pub fn row_bounds(items: &[CustomEntry], s: f32) -> Vec<(f32, f32)> {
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
    let h = row_bounds(items, s)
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
    row_bounds(items, s)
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
    paint_panel(p, items, hot, 0.0, 0.0, w, h);
}

pub fn paint_panel(
    p: &mut Painter,
    items: &[CustomEntry],
    hot: Option<usize>,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let bg = Color {
        a: 1.0,
        ..pal.overlay_bg
    };
    let card = px_rect(ox, oy, ox + w, oy + h);
    let border = if luna_ui::palette::effects() {
        pal.stroke
    } else {
        pal.divider
    };
    p.draw_card(card, 8.0 * s, bg, border);
    for (i, (&(top, bottom), entry)) in row_bounds(items, s).iter().zip(items).enumerate() {
        let Some(item) = entry else {
            let mid = oy + ((top + bottom) / 2.0).round();
            p.fill(
                px_rect(ox + 12.0 * s, mid, ox + w - 12.0 * s, mid + 1.0),
                pal.divider,
            );
            continue;
        };
        if hot == Some(i) && item.enabled {
            p.fill_round(
                px_rect(ox + 4.0 * s, oy + top, ox + w - 4.0 * s, oy + bottom),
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
                px_rect(ox + 10.0 * s, oy + top, ox + 36.0 * s, oy + bottom),
                icon_color,
            );
        }
        let text_right = if item.has_sub {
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
            &item.label,
            &fonts.body,
            px_rect(ox + 42.0 * s, oy + top, text_right, oy + bottom),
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
