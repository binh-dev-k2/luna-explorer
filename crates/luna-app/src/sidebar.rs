//! Sidebar: Quick access, This PC drives, Recycle Bin, Network and Tags. Collapses to an icon rail.

#[path = "sidebar_tags.rs"]
mod tag_rows;
pub use tag_rows::SidebarTag;

use luna_core::places::{Drive, DriveKind, Place, PlaceKind};

pub const SIDEBAR_DIP: f32 = 220.0;
pub const SIDEBAR_COLLAPSED_DIP: f32 = 52.0;
/// Below this window width (DIP) the sidebar is hidden to give the list room.
pub const SIDEBAR_MIN_WINDOW_DIP: f32 = 640.0;
const PAD_DIP: f32 = 10.0;

/// Collapsible groups in the expanded sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    QuickAccess,
    Favorites,
    ThisPc,
    Tags,
}

impl Section {
    pub fn bit(self) -> u8 {
        match self {
            Self::QuickAccess => 1 << 0,
            Self::ThisPc => 1 << 1,
            Self::Tags => 1 << 2,
            Self::Favorites => 1 << 3,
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
    Favorite {
        is_dir: bool,
    },
    Drive(DriveKind),
    Mtp(luna_core::wpd_path::MtpKind),
    RecycleBin,
    Network,
    Linux,
    Tag(String, (u8, u8, u8)),
    NewTag,
    PageBar {
        active: usize,
        total: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: ItemKind,
    pub label: String,
    pub path: Option<String>,
    pub detail: String,
    pub usage: Option<f32>,
    pub missing: bool,
    pub top: f32,
    pub bottom: f32,
}

/// Interactive region hit in the sidebar (navigation item, section toggle, or page switcher).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideHit {
    Item(usize),
    Section(Section),
    PagePrev,
    PageNext,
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

/// Available vertical height of the sidebar item list.
pub fn list_height(sidebar_h: f32, _s: f32) -> f32 {
    sidebar_h.max(0.0)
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

#[cfg(test)]
pub fn build_with_tags(
    places: &[Place],
    pins: &[String],
    drives: &[Drive],
    tags: &[SidebarTag],
    s: f32,
    collapsed: bool,
    sections_collapsed: u8,
) -> Vec<Item> {
    let pin_rows: Vec<(String, bool)> = pins.iter().map(|p| (p.clone(), false)).collect();
    build_with_extras(
        places,
        &pin_rows,
        &[],
        drives,
        tags,
        s,
        collapsed,
        sections_collapsed,
    )
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub fn build_with_extras(
    places: &[Place],
    pins: &[(String, bool)],
    favorites: &[(String, bool, bool)],
    drives: &[Drive],
    tags: &[SidebarTag],
    s: f32,
    collapsed: bool,
    sections_collapsed: u8,
) -> Vec<Item> {
    build_with_all(
        places,
        pins,
        favorites,
        drives,
        &[],
        tags,
        s,
        collapsed,
        sections_collapsed,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_with_all(
    places: &[Place],
    pins: &[(String, bool)],
    favorites: &[(String, bool, bool)],
    drives: &[Drive],
    devices: &[luna_core::wpd_path::MtpDevice],
    tags: &[SidebarTag],
    s: f32,
    collapsed: bool,
    sections_collapsed: u8,
) -> Vec<Item> {
    let place_dip = crate::layout::sidebar_dips(crate::display::opts().density).0;
    let opts = crate::display::opts();
    let mut items = Vec::new();
    let mut y = PAD_DIP * s;
    let hide = |sec: Section| !collapsed && (sections_collapsed & sec.bit()) != 0;
    let push_item = |items: &mut Vec<Item>, y: &mut f32, kind, label: &str, path: &str, h: f32| {
        items.push(Item {
            kind,
            label: label.to_owned(),
            path: Some(path.to_owned()),
            detail: String::new(),
            usage: None,
            missing: false,
            top: *y,
            bottom: *y + h * s,
        });
        *y += h * s;
    };
    push_item(
        &mut items,
        &mut y,
        ItemKind::Home,
        "Home",
        crate::home::HOME,
        place_dip,
    );
    let mut drives_pos = None;
    for (idx, &sec_id) in opts.sidebar_order.iter().enumerate() {
        if !opts.sidebar_shown(sec_id) {
            continue;
        }
        match sec_id {
            crate::display::SidebarSectionId::Pinned => {
                tag_rows::append_pinned(
                    places,
                    pins,
                    s,
                    collapsed,
                    hide(Section::QuickAccess),
                    &mut y,
                    &mut items,
                );
                tag_rows::append_favorites(
                    favorites,
                    s,
                    collapsed,
                    hide(Section::Favorites),
                    &mut y,
                    &mut items,
                );
            }
            crate::display::SidebarSectionId::Drives => {
                drives_pos = Some(idx);
                tag_rows::append_drives(
                    drives,
                    s,
                    collapsed,
                    hide(Section::ThisPc),
                    &mut y,
                    &mut items,
                );
                if !hide(Section::ThisPc) {
                    for d in devices {
                        push_item(
                            &mut items,
                            &mut y,
                            ItemKind::Mtp(d.kind),
                            &d.name,
                            &luna_core::wpd_path::device_root(&d.id),
                            place_dip,
                        );
                    }
                }
            }
            crate::display::SidebarSectionId::RecycleBin => {
                if !hide(Section::ThisPc) || drives_pos.is_none_or(|dp| idx < dp) {
                    push_item(
                        &mut items,
                        &mut y,
                        ItemKind::RecycleBin,
                        "Recycle Bin",
                        crate::recycle::RECYCLE_BIN,
                        place_dip,
                    );
                }
            }
            crate::display::SidebarSectionId::Network => {
                if !hide(Section::ThisPc) || drives_pos.is_none_or(|dp| idx < dp) {
                    push_item(
                        &mut items,
                        &mut y,
                        ItemKind::Network,
                        "Network",
                        crate::recycle::NETWORK_SHELL,
                        place_dip,
                    );
                }
            }
            crate::display::SidebarSectionId::Linux => {
                if opts.wsl_available {
                    push_item(
                        &mut items,
                        &mut y,
                        ItemKind::Linux,
                        "Linux",
                        r"\\wsl$",
                        place_dip,
                    );
                }
            }
            crate::display::SidebarSectionId::Tags => {
                if opts.show_sidebar_tags {
                    tag_rows::append(tags, s, collapsed, hide(Section::Tags), &mut y, &mut items);
                }
            }
        }
    }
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
        Some(it) => matches!(
            it.kind,
            ItemKind::Section(Section::QuickAccess, _) | ItemKind::Pinned
        ),
        None => items.last().is_some_and(|it| y >= it.bottom),
    }
}

/// Clickable navigation item at a y coordinate relative to the sidebar top.
pub fn hit(items: &[Item], y: f32) -> Option<usize> {
    items.iter().position(|it| {
        (it.path.is_some() || it.kind == ItemKind::NewTag) && y >= it.top && y < it.bottom
    })
}

/// Classifies a sidebar point against section headers, page switcher, and scrollable items.
#[cfg(test)]
pub fn hit_at(items: &[Item], y: f32, sidebar_h: f32, s: f32) -> Option<SideHit> {
    hit_at_x(items, 0.0, 220.0 * s, y, sidebar_h, s)
}

pub fn hit_at_x(
    items: &[Item],
    x: f32,
    w: f32,
    y: f32,
    sidebar_h: f32,
    _s: f32,
) -> Option<SideHit> {
    if y < 0.0 || y >= sidebar_h {
        return None;
    }
    if let Some(it) = items.iter().find(|it| y >= it.top && y < it.bottom) {
        match it.kind {
            ItemKind::PageBar { .. } => {
                if x < w * 0.5 {
                    return Some(SideHit::PagePrev);
                } else {
                    return Some(SideHit::PageNext);
                }
            }
            ItemKind::Section(sec, _) => return Some(SideHit::Section(sec)),
            _ => {}
        }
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

#[path = "sidebar_paint.rs"]
mod paint_mod;
pub use paint_mod::paint;

#[cfg(test)]
#[path = "sidebar_tests.rs"]
mod tests;
