//! Sidebar: Quick access folders and This PC drives. Layout is pure; painting uses glyphs.

use luna_core::format;
use luna_core::places::{Drive, DriveKind, Place, PlaceKind};
use luna_render::{px_rect, rgba};
use luna_ui::theme::PALETTE;
use luna_ui::Painter;

pub const SIDEBAR_DIP: f32 = 220.0;
/// Below this window width (DIP) the sidebar is hidden to give the list room.
pub const SIDEBAR_MIN_WINDOW_DIP: f32 = 640.0;
const PAD_DIP: f32 = 10.0;
const SECTION_DIP: f32 = 30.0;
const PLACE_DIP: f32 = 32.0;
const DRIVE_DIP: f32 = 52.0;

#[derive(Clone, Debug, PartialEq)]
pub enum ItemKind {
    Section,
    Place(PlaceKind),
    Drive(DriveKind),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: ItemKind,
    pub label: String,
    pub path: Option<String>,
    pub detail: String,
    pub usage: Option<f32>,
    pub top: f32,
    pub bottom: f32,
}

/// Sidebar width in pixels for a window width, 0 when too narrow.
pub fn width_for(window_w: f32, s: f32) -> f32 {
    if window_w < SIDEBAR_MIN_WINDOW_DIP * s {
        0.0
    } else {
        (SIDEBAR_DIP * s).round()
    }
}

pub fn build(places: &[Place], drives: &[Drive], s: f32) -> Vec<Item> {
    let mut items = Vec::new();
    let mut y = PAD_DIP * s;
    let mut push = |kind, label: String, path, detail: String, usage, h: f32| {
        items.push(Item {
            kind,
            label,
            path,
            detail,
            usage,
            top: y,
            bottom: y + h * s,
        });
        y += h * s;
    };
    push(
        ItemKind::Section,
        "Quick access".into(),
        None,
        String::new(),
        None,
        SECTION_DIP,
    );
    for p in places {
        push(
            ItemKind::Place(p.kind),
            p.label.into(),
            Some(p.path.clone()),
            String::new(),
            None,
            PLACE_DIP,
        );
    }
    push(
        ItemKind::Section,
        "This PC".into(),
        None,
        String::new(),
        None,
        SECTION_DIP,
    );
    for d in drives {
        let detail = if d.total > 0 {
            format!(
                "{} free of {}",
                format::bytes(d.free),
                format::bytes(d.total)
            )
        } else {
            String::new()
        };
        let h = if d.total > 0 { DRIVE_DIP } else { PLACE_DIP };
        push(
            ItemKind::Drive(d.kind),
            d.title(),
            Some(d.root.clone()),
            detail,
            d.used_fraction(),
            h,
        );
    }
    items
}

/// Clickable item at a y coordinate relative to the sidebar top.
pub fn hit(items: &[Item], y: f32) -> Option<usize> {
    items
        .iter()
        .position(|it| it.path.is_some() && y >= it.top && y < it.bottom)
}

fn glyph(kind: &ItemKind) -> &'static str {
    match kind {
        ItemKind::Section => "",
        ItemKind::Place(PlaceKind::Desktop) => "\u{E7F4}",
        ItemKind::Place(PlaceKind::Downloads) => "\u{E896}",
        ItemKind::Place(PlaceKind::Documents) => "\u{E8A5}",
        ItemKind::Place(PlaceKind::Pictures) => "\u{E91B}",
        ItemKind::Place(PlaceKind::Music) => "\u{EC4F}",
        ItemKind::Place(PlaceKind::Videos) => "\u{E714}",
        ItemKind::Drive(DriveKind::Removable) => "\u{E88E}",
        ItemKind::Drive(DriveKind::Network) => "\u{E8CE}",
        ItemKind::Drive(DriveKind::Optical) => "\u{E958}",
        ItemKind::Drive(_) => "\u{EDA2}",
    }
}

/// `true` when `current` is this item's folder (case-insensitive, ignoring a trailing slash).
pub fn is_current(item: &Item, current: &str) -> bool {
    let norm = |p: &str| p.trim_end_matches('\\').to_lowercase();
    item.path
        .as_deref()
        .is_some_and(|p| norm(p) == norm(current))
}

pub fn paint(p: &mut Painter, items: &[Item], w: f32, h: f32, current: &str, hover: Option<usize>) {
    let s = p.scale;
    let fonts = p.fonts;
    p.fill(px_rect(0.0, 0.0, w, h), rgba(14, 16, 28, 0.45));
    p.fill(px_rect(w - 1.0, 0.0, w, h), PALETTE.divider);
    for (i, it) in items.iter().enumerate() {
        if it.kind == ItemKind::Section {
            p.text(
                &it.label,
                &fonts.header,
                px_rect(16.0 * s, it.top, w - 8.0 * s, it.bottom),
                PALETTE.text_muted,
            );
            continue;
        }
        let band = px_rect(8.0 * s, it.top + 1.0, w - 8.0 * s, it.bottom - 1.0);
        if is_current(it, current) {
            p.fill_round(band, 6.0 * s, PALETTE.selected);
        } else if hover == Some(i) {
            p.fill_round(band, 6.0 * s, PALETTE.hover);
        }
        let line_h = PLACE_DIP * s;
        let glyph_rect = px_rect(14.0 * s, it.top, 40.0 * s, it.top + line_h);
        p.text(
            glyph(&it.kind),
            &fonts.icons,
            glyph_rect,
            PALETTE.selected_edge,
        );
        p.text(
            &it.label,
            &fonts.body,
            px_rect(44.0 * s, it.top, w - 12.0 * s, it.top + line_h),
            PALETTE.text,
        );
        if let Some(used) = it.usage {
            let (x0, x1) = (44.0 * s, w - 16.0 * s);
            let y = it.top + line_h - 4.0 * s;
            p.fill_round(
                px_rect(x0, y, x1, y + 4.0 * s),
                2.0 * s,
                rgba(255, 255, 255, 0.10),
            );
            let color = if used > 0.9 {
                rgba(232, 96, 96, 0.95)
            } else {
                PALETTE.selected_edge
            };
            p.fill_round(
                px_rect(x0, y, x0 + (x1 - x0) * used.clamp(0.0, 1.0), y + 4.0 * s),
                2.0 * s,
                color,
            );
            p.text(
                &it.detail,
                &fonts.header,
                px_rect(x0, y + 4.0 * s, x1, it.bottom),
                PALETTE.text_muted,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{build, hit, is_current, width_for, ItemKind};
    use luna_core::places::{Drive, DriveKind, Place, PlaceKind};

    fn sample() -> (Vec<Place>, Vec<Drive>) {
        let places = vec![Place {
            kind: PlaceKind::Downloads,
            label: "Downloads",
            path: r"C:\Users\u\Downloads".into(),
        }];
        let drives = vec![
            Drive {
                root: r"C:\".into(),
                label: "OS".into(),
                kind: DriveKind::Fixed,
                total: 100,
                free: 5,
            },
            Drive {
                root: r"Z:\".into(),
                label: String::new(),
                kind: DriveKind::Network,
                total: 0,
                free: 0,
            },
        ];
        (places, drives)
    }

    #[test]
    fn builds_sections_and_hits_only_clickable_items() {
        let (p, d) = sample();
        let items = build(&p, &d, 1.0);
        assert_eq!(items.len(), 5);
        assert_eq!(items[0].kind, ItemKind::Section);
        assert_eq!(items[3].label, "OS (C:)");
        assert!(items[3].detail.contains("free of"));
        assert_eq!(hit(&items, items[0].top + 1.0), None);
        assert_eq!(hit(&items, items[1].top + 1.0), Some(1));
        assert_eq!(hit(&items, items[4].bottom + 50.0), None);
        assert!(items[3].bottom - items[3].top > items[4].bottom - items[4].top);
    }

    #[test]
    fn current_matching_and_width() {
        let (p, d) = sample();
        let items = build(&p, &d, 1.0);
        assert!(is_current(&items[3], r"c:"));
        assert!(is_current(&items[1], r"C:\Users\u\Downloads\"));
        assert!(!is_current(&items[0], r"C:\"));
        assert_eq!(width_for(600.0, 1.0), 0.0);
        assert_eq!(width_for(1200.0, 1.5), 330.0);
    }
}
