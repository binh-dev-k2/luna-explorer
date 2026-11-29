//! Sidebar: Quick access folders and This PC drives. Layout is pure; painting uses glyphs.

use luna_core::format;
use luna_core::places::{Drive, DriveKind, Place, PlaceKind};
use luna_render::px_rect;
use luna_ui::theme::palette;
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
    Home,
    Section,
    Place(PlaceKind),
    /// A folder the user pinned.
    Pinned,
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

pub fn build(places: &[Place], pins: &[String], drives: &[Drive], s: f32) -> Vec<Item> {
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
        ItemKind::Home,
        "Home".into(),
        Some(crate::home::HOME.to_owned()),
        String::new(),
        None,
        PLACE_DIP,
    );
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
    for pin in pins {
        let label = luna_core::path::segments(pin)
            .last()
            .map_or_else(|| pin.clone(), |(l, _)| l.clone());
        push(
            ItemKind::Pinned,
            label,
            Some(pin.clone()),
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

/// Shifts items up by `scroll` (clamped so the last item stays reachable). Returns the items
/// and the scroll actually applied.
pub fn scrolled(items: Vec<Item>, scroll: f32, visible: f32, s: f32) -> (Vec<Item>, f32) {
    let content = items.last().map_or(0.0, |it| it.bottom) + PAD_DIP * s;
    let scroll = scroll.clamp(0.0, (content - visible).max(0.0));
    let items = items
        .into_iter()
        .map(|it| Item {
            top: it.top - scroll,
            bottom: it.bottom - scroll,
            ..it
        })
        .collect();
    (items, scroll)
}

/// Where dropping folders pins them: the "Quick access" heading, or the empty space below
/// the last item.
pub fn is_pin_zone(items: &[Item], y: f32) -> bool {
    match items.iter().find(|it| y >= it.top && y < it.bottom) {
        Some(it) => it.kind == ItemKind::Section && it.label == "Quick access",
        None => items.last().is_some_and(|it| y >= it.bottom),
    }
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
        ItemKind::Home => "\u{E80F}",
        ItemKind::Place(PlaceKind::Desktop) => "\u{E7F4}",
        ItemKind::Place(PlaceKind::Downloads) => "\u{E896}",
        ItemKind::Place(PlaceKind::Documents) => "\u{E8A5}",
        ItemKind::Place(PlaceKind::Pictures) => "\u{E91B}",
        ItemKind::Place(PlaceKind::Music) => "\u{EC4F}",
        ItemKind::Place(PlaceKind::Videos) => "\u{E714}",
        ItemKind::Pinned => "\u{E718}",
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
    // Chrome is a light tint over Mica; the content layer's edge separates it from the list.
    p.fill(px_rect(0.0, 0.0, w, h), palette().surface);
    for (i, it) in items.iter().enumerate() {
        if it.kind == ItemKind::Section {
            p.text(
                &it.label,
                &fonts.header,
                px_rect(16.0 * s, it.top, w - 8.0 * s, it.bottom),
                palette().text_muted,
            );
            continue;
        }
        let band = px_rect(8.0 * s, it.top + 1.0, w - 8.0 * s, it.bottom - 1.0);
        if is_current(it, current) {
            p.fill_round(band, 6.0 * s, palette().selected);
            // Fluent navigation pill marks the current place.
            let mid = it.top + PLACE_DIP * s / 2.0;
            p.fill_round(
                px_rect(8.0 * s, mid - 8.0 * s, 11.0 * s, mid + 8.0 * s),
                1.5 * s,
                palette().accent,
            );
        } else if hover == Some(i) {
            p.fill_round(band, 6.0 * s, palette().hover);
        }
        let line_h = PLACE_DIP * s;
        let glyph_rect = px_rect(14.0 * s, it.top, 40.0 * s, it.top + line_h);
        p.text(glyph(&it.kind), &fonts.icons, glyph_rect, palette().accent);
        let label_rect = px_rect(44.0 * s, it.top, w - 12.0 * s, it.top + line_h);
        if it.kind == ItemKind::Pinned {
            // A folder name, not a UI label.
            p.text_raw(&it.label, &fonts.body, label_rect, palette().text);
        } else {
            p.text(&it.label, &fonts.body, label_rect, palette().text);
        }
        if let Some(used) = it.usage {
            let (x0, x1) = (44.0 * s, w - 16.0 * s);
            let y = it.top + line_h - 4.0 * s;
            p.fill_round(px_rect(x0, y, x1, y + 4.0 * s), 2.0 * s, palette().track);
            let color = if used > 0.9 {
                palette().danger
            } else {
                palette().accent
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
                palette().text_muted,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{build, hit, is_current, scrolled, width_for, ItemKind, PAD_DIP};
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
    fn pin_zone_is_the_heading_and_the_space_below() {
        let (p, d) = sample();
        let items = build(&p, &[], &d, 1.0);
        let heading = &items[1];
        assert!(super::is_pin_zone(&items, heading.top + 1.0));
        assert!(!super::is_pin_zone(&items, items[2].top + 1.0), "a place");
        assert!(super::is_pin_zone(
            &items,
            items.last().unwrap().bottom + 5.0
        ));
    }

    #[test]
    fn scrolling_is_clamped_to_the_content() {
        let (p, d) = sample();
        let items = build(&p, &[], &d, 1.0);
        let bottom = items.last().unwrap().bottom;
        let (moved, s) = scrolled(items.clone(), 50.0, bottom - 100.0, 1.0);
        assert_eq!(s, 50.0);
        assert_eq!(moved[0].top, items[0].top - 50.0);
        let (_, s) = scrolled(items.clone(), 9999.0, bottom - 100.0, 1.0);
        assert!((s - (100.0 + PAD_DIP)).abs() < 0.01, "clamped");
        let (_, s) = scrolled(items, 30.0, 5000.0, 1.0);
        assert_eq!(s, 0.0, "fits: no scroll");
    }

    #[test]
    fn builds_sections_and_hits_only_clickable_items() {
        let (p, d) = sample();
        let items = build(&p, &[], &d, 1.0);
        assert_eq!(items.len(), 6);
        assert_eq!(items[1].kind, ItemKind::Section);
        assert_eq!(items[4].label, "OS (C:)");
        assert!(items[4].detail.contains("free of"));
        assert_eq!(hit(&items, items[1].top + 1.0), None);
        assert_eq!(hit(&items, items[2].top + 1.0), Some(2));
        assert_eq!(hit(&items, items[5].bottom + 50.0), None);
        assert!(items[4].bottom - items[4].top > items[5].bottom - items[5].top);
    }

    #[test]
    fn current_matching_and_width() {
        let (p, d) = sample();
        let items = build(&p, &[], &d, 1.0);
        assert!(is_current(&items[4], r"c:"));
        assert!(is_current(&items[2], r"C:\Users\u\Downloads\"));
        assert!(!is_current(&items[1], r"C:\"));
        assert_eq!(width_for(600.0, 1.0), 0.0);
        assert_eq!(width_for(1200.0, 1.5), 330.0);
    }
}
