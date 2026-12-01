//! Sidebar: Quick access, This PC drives, Recycle Bin and Network. Collapses to an icon rail.

use luna_core::format;
use luna_core::places::{Drive, DriveKind, Place, PlaceKind};
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

pub const SIDEBAR_DIP: f32 = 220.0;
pub const SIDEBAR_COLLAPSED_DIP: f32 = 52.0;
/// Below this window width (DIP) the sidebar is hidden to give the list room.
pub const SIDEBAR_MIN_WINDOW_DIP: f32 = 640.0;
pub const TOGGLE_DIP: f32 = 38.0;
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
    RecycleBin,
    Network,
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

/// Interactive region hit in the sidebar (either a navigation item or the collapse button).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideHit {
    Item(usize),
    Toggle,
}

/// Sidebar width in pixels for a window width and collapsed state, 0 when too narrow.
pub fn width_for(window_w: f32, s: f32, collapsed: bool) -> f32 {
    if window_w < SIDEBAR_MIN_WINDOW_DIP * s {
        0.0
    } else if collapsed {
        (SIDEBAR_COLLAPSED_DIP * s).round()
    } else {
        (SIDEBAR_DIP * s).round()
    }
}

/// Vertical height above the bottom toggle button.
pub fn list_height(sidebar_h: f32, s: f32) -> f32 {
    (sidebar_h - TOGGLE_DIP * s).max(0.0)
}

/// `true` when local sidebar `y` falls inside the bottom collapse/expand button.
pub fn hit_toggle(y: f32, sidebar_h: f32, s: f32) -> bool {
    sidebar_h > 0.0 && y >= list_height(sidebar_h, s) && y < sidebar_h
}

pub fn build(
    places: &[Place],
    pins: &[String],
    drives: &[Drive],
    s: f32,
    collapsed: bool,
) -> Vec<Item> {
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
    if !collapsed {
        push(
            ItemKind::Section,
            "Quick access".into(),
            None,
            String::new(),
            None,
            SECTION_DIP,
        );
    }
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
    if !collapsed {
        push(
            ItemKind::Section,
            "This PC".into(),
            None,
            String::new(),
            None,
            SECTION_DIP,
        );
    }
    for d in drives {
        let detail = if !collapsed && d.total > 0 {
            format!(
                "{} free of {}",
                format::bytes(d.free),
                format::bytes(d.total)
            )
        } else {
            String::new()
        };
        let h = if !collapsed && d.total > 0 {
            DRIVE_DIP
        } else {
            PLACE_DIP
        };
        push(
            ItemKind::Drive(d.kind),
            d.title(),
            Some(d.root.clone()),
            detail,
            (!collapsed).then(|| d.used_fraction()).flatten(),
            h,
        );
    }
    push(
        ItemKind::RecycleBin,
        "Recycle Bin".into(),
        Some(crate::recycle::RECYCLE_BIN.to_owned()),
        String::new(),
        None,
        PLACE_DIP,
    );
    push(
        ItemKind::Network,
        "Network".into(),
        Some(crate::recycle::NETWORK_SHELL.to_owned()),
        String::new(),
        None,
        PLACE_DIP,
    );
    items
}

/// Shifts items up by `scroll` (clamped so the last item stays reachable above the toggle strip).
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

/// Classifies a sidebar point against the toggle strip and scrollable items.
pub fn hit_at(items: &[Item], y: f32, sidebar_h: f32, s: f32) -> Option<SideHit> {
    if y < 0.0 || y >= sidebar_h {
        return None;
    }
    if hit_toggle(y, sidebar_h, s) {
        return Some(SideHit::Toggle);
    }
    hit(items, y).map(SideHit::Item)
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
        ItemKind::RecycleBin => "\u{E74D}",
        ItemKind::Network => "\u{E968}",
    }
}

/// `true` when `current` is this item's folder (case-insensitive, ignoring a trailing slash).
pub fn is_current(item: &Item, current: &str) -> bool {
    let norm = |p: &str| p.trim_end_matches('\\').to_lowercase();
    item.path
        .as_deref()
        .is_some_and(|p| norm(p) == norm(current))
}

pub fn paint(
    p: &mut Painter,
    items: &[Item],
    w: f32,
    h: f32,
    current: &str,
    hover: Option<SideHit>,
    collapsed: bool,
) {
    let s = p.scale;
    let fonts = p.fonts;
    p.fill(px_rect(0.0, 0.0, w, h), palette().surface);
    let list_h = list_height(h, s);
    let hot_item = match hover {
        Some(SideHit::Item(i)) => Some(i),
        _ => None,
    };
    p.push_clip(px_rect(0.0, 0.0, w, list_h));
    for (i, it) in items.iter().enumerate() {
        if it.bottom <= 0.0 || it.top >= list_h {
            continue;
        }
        if it.kind == ItemKind::Section {
            p.text(
                &it.label,
                &fonts.header,
                px_rect(16.0 * s, it.top, w - 8.0 * s, it.bottom),
                palette().text_muted,
            );
            continue;
        }
        let side_pad = if collapsed { 6.0 * s } else { 8.0 * s };
        let band = px_rect(side_pad, it.top + 1.0, w - side_pad, it.bottom - 1.0);
        if is_current(it, current) {
            p.fill_round(band, 6.0 * s, palette().selected);
            let mid = it.top + PLACE_DIP * s / 2.0;
            p.fill_round(
                px_rect(side_pad, mid - 8.0 * s, side_pad + 3.0 * s, mid + 8.0 * s),
                1.5 * s,
                palette().accent,
            );
        } else if hot_item == Some(i) {
            p.fill_round(band, 6.0 * s, palette().hover);
        }
        let line_h = PLACE_DIP * s;
        if collapsed {
            let icon_rect = px_rect(side_pad, it.top, w - side_pad, it.top + line_h);
            p.text(glyph(&it.kind), &fonts.icons, icon_rect, palette().accent);
            continue;
        }
        let glyph_rect = px_rect(14.0 * s, it.top, 40.0 * s, it.top + line_h);
        p.text(glyph(&it.kind), &fonts.icons, glyph_rect, palette().accent);
        let label_rect = px_rect(44.0 * s, it.top, w - 12.0 * s, it.top + line_h);
        if it.kind == ItemKind::Pinned {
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
    p.pop_clip();
    paint_toggle(p, w, h, list_h, hover == Some(SideHit::Toggle), collapsed);
}

fn paint_toggle(p: &mut Painter, w: f32, h: f32, list_h: f32, hot: bool, collapsed: bool) {
    let (s, fonts, pal) = (p.scale, p.fonts, palette());
    p.fill(px_rect(0.0, list_h, w, list_h + 1.0), pal.divider);
    let pad = 6.0 * s;
    let band = px_rect(pad, list_h + 4.0 * s, w - pad, h - 4.0 * s);
    if hot {
        p.fill_round(band, 6.0 * s, pal.hover);
    }
    let glyph_str = if collapsed { "\u{E8A0}" } else { "\u{E89F}" };
    if collapsed {
        p.text(glyph_str, &fonts.icons, band, pal.text_muted);
    } else {
        let icon_rect = px_rect(14.0 * s, list_h, 40.0 * s, h);
        p.text(glyph_str, &fonts.icons, icon_rect, pal.text_muted);
        p.text(
            "Collapse sidebar",
            &fonts.body,
            px_rect(44.0 * s, list_h, w - 12.0 * s, h),
            pal.text_muted,
        );
    }
}

#[cfg(test)]
#[path = "sidebar_tests.rs"]
mod tests;
