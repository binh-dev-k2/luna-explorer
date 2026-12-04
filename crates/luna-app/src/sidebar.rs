//! Sidebar: Quick access, This PC drives, Recycle Bin, Network and Tags. Collapses to an icon rail.

#[path = "sidebar_tags.rs"]
mod tag_rows;
pub use tag_rows::SidebarTag;

use luna_core::format;
use luna_core::places::{Drive, DriveKind, Place, PlaceKind};
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

pub const SIDEBAR_DIP: f32 = 220.0;
pub const SIDEBAR_COLLAPSED_DIP: f32 = 52.0;
/// Below this window width (DIP) the sidebar is hidden to give the list room.
pub const SIDEBAR_MIN_WINDOW_DIP: f32 = 640.0;
pub const TOGGLE_DIP: f32 = crate::layout::STATUS_DIP;
const PAD_DIP: f32 = 10.0;

/// Collapsible groups in the expanded sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    QuickAccess,
    ThisPc,
    Tags,
}

impl Section {
    pub fn bit(self) -> u8 {
        match self {
            Self::QuickAccess => 1 << 0,
            Self::ThisPc => 1 << 1,
            Self::Tags => 1 << 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ItemKind {
    Home,
    Section(Section, bool),
    Place(PlaceKind),
    /// A folder the user pinned.
    Pinned,
    Drive(DriveKind),
    RecycleBin,
    Network,
    Tag(String, (u8, u8, u8)),
    NewTag,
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

/// Interactive region hit in the sidebar (navigation item, section toggle, or bottom rail button).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideHit {
    Item(usize),
    Section(Section),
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
    (sidebar_h - (TOGGLE_DIP * s).round()).max(0.0)
}

/// `true` when local sidebar `y` falls inside the bottom collapse/expand button.
pub fn hit_toggle(y: f32, sidebar_h: f32, s: f32) -> bool {
    sidebar_h > 0.0 && y >= list_height(sidebar_h, s) && y < sidebar_h
}

#[cfg(test)]
pub fn build(
    places: &[Place],
    pins: &[String],
    drives: &[Drive],
    s: f32,
    collapsed: bool,
) -> Vec<Item> {
    let tags = tag_rows::default_tags();
    build_with_tags(places, pins, drives, &tags, s, collapsed, 0)
}

pub fn build_with_tags(
    places: &[Place],
    pins: &[String],
    drives: &[Drive],
    tags: &[SidebarTag],
    s: f32,
    collapsed: bool,
    sections_collapsed: u8,
) -> Vec<Item> {
    let (place_dip, section_dip, drive_dip) =
        crate::layout::sidebar_dips(crate::display::opts().density);
    let mut items = Vec::new();
    let mut y = PAD_DIP * s;
    let hide = |sec: Section| !collapsed && (sections_collapsed & sec.bit()) != 0;
    {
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
            place_dip,
        );
        if !collapsed {
            push(
                ItemKind::Section(Section::QuickAccess, hide(Section::QuickAccess)),
                "Quick access".into(),
                None,
                String::new(),
                None,
                section_dip,
            );
        }
        if !hide(Section::QuickAccess) {
            for p in places {
                push(
                    ItemKind::Place(p.kind),
                    p.label.into(),
                    Some(p.path.clone()),
                    String::new(),
                    None,
                    place_dip,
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
                    place_dip,
                );
            }
        }
        if !collapsed {
            push(
                ItemKind::Section(Section::ThisPc, hide(Section::ThisPc)),
                "This PC".into(),
                None,
                String::new(),
                None,
                section_dip,
            );
        }
        if !hide(Section::ThisPc) {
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
                    drive_dip
                } else {
                    place_dip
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
                place_dip,
            );
            push(
                ItemKind::Network,
                "Network".into(),
                Some(crate::recycle::NETWORK_SHELL.to_owned()),
                String::new(),
                None,
                place_dip,
            );
        }
    }
    tag_rows::append(tags, s, collapsed, hide(Section::Tags), &mut y, &mut items);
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
        Some(it) => matches!(it.kind, ItemKind::Section(Section::QuickAccess, _)),
        None => items.last().is_some_and(|it| y >= it.bottom),
    }
}

/// Clickable navigation item at a y coordinate relative to the sidebar top.
pub fn hit(items: &[Item], y: f32) -> Option<usize> {
    items.iter().position(|it| {
        (it.path.is_some() || it.kind == ItemKind::NewTag) && y >= it.top && y < it.bottom
    })
}

/// Classifies a sidebar point against the toggle strip, section headers, and scrollable items.
pub fn hit_at(items: &[Item], y: f32, sidebar_h: f32, s: f32) -> Option<SideHit> {
    if y < 0.0 || y >= sidebar_h {
        return None;
    }
    if hit_toggle(y, sidebar_h, s) {
        return Some(SideHit::Toggle);
    }
    if let Some(ItemKind::Section(sec, _)) = items
        .iter()
        .find(|it| y >= it.top && y < it.bottom)
        .map(|it| &it.kind)
    {
        return Some(SideHit::Section(*sec));
    }
    hit(items, y).map(SideHit::Item)
}

/// `true` when `current` is this item's folder (case-insensitive, ignoring a trailing slash).
pub fn is_current(item: &Item, current: &str) -> bool {
    let norm = |p: &str| p.trim_end_matches('\\').to_lowercase();
    item.path
        .as_deref()
        .is_some_and(|p| norm(p) == norm(current))
}

#[allow(clippy::too_many_arguments)]
pub fn paint(
    p: &mut Painter,
    items: &[Item],
    w: f32,
    h: f32,
    current: &str,
    hover: Option<SideHit>,
    collapsed: bool,
    ind_y: Option<f32>,
) {
    let s = p.scale;
    let fonts = p.fonts;
    let pal = palette();
    p.fill(px_rect(0.0, 0.0, w, h), pal.surface);
    p.fill(px_rect(w - 1.0, 0.0, w, h), pal.divider);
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
        if let ItemKind::Section(sec, is_collapsed) = it.kind {
            tag_rows::paint_section(p, it, is_collapsed, hover == Some(SideHit::Section(sec)), w);
            continue;
        }
        let side_pad = if collapsed { 6.0 * s } else { 8.0 * s };
        tag_rows::paint_band(
            p,
            it,
            is_current(it, current),
            hot_item == Some(i),
            w,
            side_pad,
            ind_y.is_some(),
        );
        let line_h = crate::layout::sidebar_dips(crate::display::opts().density).0 * s;
        if let ItemKind::Tag(_, rgb) = it.kind {
            tag_rows::paint_item(p, it, rgb, collapsed, line_h, w);
            continue;
        }
        if collapsed {
            let icon_rect = px_rect(side_pad, it.top, w - side_pad, it.top + line_h);
            p.text(
                tag_rows::glyph(&it.kind),
                &fonts.icons,
                icon_rect,
                palette().accent,
            );
            continue;
        }
        let icon_color = if it.kind == ItemKind::NewTag {
            palette().text_muted
        } else {
            palette().accent
        };
        let glyph_rect = px_rect(14.0 * s, it.top, 40.0 * s, it.top + line_h);
        p.text(
            tag_rows::glyph(&it.kind),
            &fonts.icons,
            glyph_rect,
            icon_color,
        );
        let label_rect = px_rect(44.0 * s, it.top, w - 12.0 * s, it.top + line_h);
        if it.kind == ItemKind::Pinned {
            p.text_raw(&it.label, &fonts.body, label_rect, palette().text);
        } else {
            let text_color = if it.kind == ItemKind::NewTag {
                palette().text_muted
            } else {
                palette().text
            };
            p.text(&it.label, &fonts.body, label_rect, text_color);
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
    if let Some(cy) = ind_y {
        let side_pad = if collapsed { 6.0 * s } else { 8.0 * s };
        tag_rows::paint_bar(p, cy, side_pad);
    }
    p.pop_clip();
    tag_rows::paint_toggle(p, w, h, list_h, hover == Some(SideHit::Toggle), collapsed);
}

#[cfg(test)]
#[path = "sidebar_tests.rs"]
mod tests;
