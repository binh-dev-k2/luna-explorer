//! Sidebar color-tag section and row drawing, split out to keep `sidebar.rs` compact.

use super::{Item, ItemKind, PAD_DIP};
use crate::layout::sidebar_dips;
use luna_core::tags::TAG_PREFIX;
use luna_render::{px_rect, rgba};
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarTag {
    pub id: String,
    pub name: String,
    pub rgb: (u8, u8, u8),
    pub count: usize,
}

#[cfg(test)]
pub(super) fn default_tags() -> Vec<SidebarTag> {
    luna_core::tags::default_tags()
        .into_iter()
        .map(|d| SidebarTag {
            id: d.id,
            name: d.name,
            rgb: d.rgb,
            count: 0,
        })
        .collect()
}

pub(super) fn paint_band(
    p: &Painter,
    it: &Item,
    current_item: bool,
    hot: bool,
    w: f32,
    side_pad: f32,
    skip_bar: bool,
) {
    let (s, pal) = (p.scale, palette());
    let band = px_rect(
        side_pad,
        it.top + 1.5 * s,
        w - side_pad,
        it.bottom - 1.5 * s,
    );
    if current_item {
        p.fill_round(band, 5.0 * s, pal.hover);
        if !skip_bar {
            let place_dip = sidebar_dips(crate::display::opts().density).0;
            paint_bar(p, it.top + place_dip * s * 0.5, side_pad);
        }
    } else if hot {
        p.fill_round(band, 5.0 * s, pal.hover);
    }
}

pub(super) fn paint_bar(p: &Painter, cy: f32, side_pad: f32) {
    let s = p.scale;
    p.fill_round(
        px_rect(side_pad, cy - 8.0 * s, side_pad + 3.0 * s, cy + 8.0 * s),
        1.5 * s,
        palette().accent,
    );
}

pub(super) fn glyph(kind: &ItemKind) -> &'static str {
    match kind {
        ItemKind::Section(..) => "",
        ItemKind::Home => "\u{E80F}",
        ItemKind::Place(k) => crate::paint::place_glyph(*k),
        ItemKind::Pinned => "\u{E718}",
        ItemKind::Favorite { is_dir: true } => "\u{E735}",
        ItemKind::Favorite { is_dir: false } => "\u{E734}",
        ItemKind::Drive(k) => crate::paint::drive_glyph(*k),
        ItemKind::Mtp(k) => crate::paint::mtp_glyph(*k),
        ItemKind::RecycleBin => "\u{E74D}",
        ItemKind::Network => "\u{E968}",
        ItemKind::Linux => "\u{E756}",
        ItemKind::Tag(..) => "\u{E8EC}",
        ItemKind::NewTag => "\u{E710}",
    }
}

pub(super) fn append_pinned(
    places: &[luna_core::places::Place],
    pins: &[(String, bool)],
    s: f32,
    collapsed: bool,
    section_collapsed: bool,
    y: &mut f32,
    items: &mut Vec<Item>,
) {
    let (place_dip, section_dip, _) = sidebar_dips(crate::display::opts().density);
    if !collapsed {
        items.push(Item {
            kind: ItemKind::Section(super::Section::QuickAccess, section_collapsed),
            label: "Quick access".into(),
            path: None,
            detail: String::new(),
            usage: None,
            missing: false,
            top: *y,
            bottom: *y + section_dip * s,
        });
        *y += section_dip * s;
    }
    if section_collapsed {
        return;
    }
    for p in places {
        items.push(Item {
            kind: ItemKind::Place(p.kind),
            label: p.label.into(),
            path: Some(p.path.clone()),
            detail: String::new(),
            usage: None,
            missing: false,
            top: *y,
            bottom: *y + place_dip * s,
        });
        *y += place_dip * s;
    }
    for (pin, missing) in pins {
        let label = luna_core::path::segments(pin)
            .last()
            .map_or_else(|| pin.clone(), |(l, _)| l.clone());
        items.push(Item {
            kind: ItemKind::Pinned,
            label,
            path: Some(pin.clone()),
            detail: String::new(),
            usage: None,
            missing: *missing,
            top: *y,
            bottom: *y + place_dip * s,
        });
        *y += place_dip * s;
    }
}

pub(super) fn append_favorites(
    favorites: &[(String, bool, bool)],
    s: f32,
    collapsed: bool,
    section_collapsed: bool,
    y: &mut f32,
    items: &mut Vec<Item>,
) {
    if favorites.is_empty() {
        return;
    }
    let (place_dip, section_dip, _) = sidebar_dips(crate::display::opts().density);
    if !collapsed {
        items.push(Item {
            kind: ItemKind::Section(super::Section::Favorites, section_collapsed),
            label: "Favorites".into(),
            path: None,
            detail: String::new(),
            usage: None,
            missing: false,
            top: *y,
            bottom: *y + section_dip * s,
        });
        *y += section_dip * s;
    }
    if section_collapsed {
        return;
    }
    for (fav, is_dir, missing) in favorites {
        let label = luna_core::path::segments(fav)
            .last()
            .map_or_else(|| fav.clone(), |(l, _)| l.clone());
        items.push(Item {
            kind: ItemKind::Favorite { is_dir: *is_dir },
            label,
            path: Some(fav.clone()),
            detail: String::new(),
            usage: None,
            missing: *missing,
            top: *y,
            bottom: *y + place_dip * s,
        });
        *y += place_dip * s;
    }
}

pub(super) fn append_drives(
    drives: &[luna_core::places::Drive],
    s: f32,
    collapsed: bool,
    section_collapsed: bool,
    y: &mut f32,
    items: &mut Vec<Item>,
) {
    let (place_dip, section_dip, drive_dip) = sidebar_dips(crate::display::opts().density);
    if !collapsed {
        items.push(Item {
            kind: ItemKind::Section(super::Section::ThisPc, section_collapsed),
            label: "This PC".into(),
            path: None,
            detail: String::new(),
            usage: None,
            missing: false,
            top: *y,
            bottom: *y + section_dip * s,
        });
        *y += section_dip * s;
    }
    if section_collapsed {
        return;
    }
    for d in drives {
        let detail = if !collapsed && d.total > 0 {
            format!(
                "{} free of {}",
                luna_core::format::bytes(d.free),
                luna_core::format::bytes(d.total)
            )
        } else {
            String::new()
        };
        let h = if !collapsed && d.total > 0 {
            drive_dip
        } else {
            place_dip
        };
        items.push(Item {
            kind: ItemKind::Drive(d.kind),
            label: d.title(),
            path: Some(d.root.clone()),
            detail,
            usage: (!collapsed).then(|| d.used_fraction()).flatten(),
            missing: false,
            top: *y,
            bottom: *y + h * s,
        });
        *y += h * s;
    }
}

pub(super) fn append(
    tags: &[SidebarTag],
    s: f32,
    collapsed: bool,
    section_collapsed: bool,
    y: &mut f32,
    items: &mut Vec<Item>,
) {
    let mut push = |kind, label: String, path, h: f32| {
        items.push(Item {
            kind,
            label,
            path,
            detail: String::new(),
            usage: None,
            missing: false,
            top: *y,
            bottom: *y + h * s,
        });
        *y += h * s;
    };
    let (place_dip, section_dip, _) = sidebar_dips(crate::display::opts().density);
    if !collapsed {
        push(
            ItemKind::Section(super::Section::Tags, section_collapsed),
            "Tags".into(),
            None,
            section_dip,
        );
    }
    if section_collapsed {
        return;
    }
    for t in tags {
        let base = crate::i18n::tr_owned(&t.name);
        let label = if t.count > 0 {
            format!("{base} ({})", t.count)
        } else {
            base
        };
        push(
            ItemKind::Tag(t.id.clone(), t.rgb),
            label,
            Some(format!("{TAG_PREFIX}{}", t.id)),
            place_dip,
        );
    }
    if !collapsed {
        push(ItemKind::NewTag, "New tag".into(), None, place_dip);
    }
}

pub(super) fn paint_item(
    p: &mut Painter,
    it: &Item,
    rgb: (u8, u8, u8),
    collapsed: bool,
    line_h: f32,
    w: f32,
) {
    let s = p.scale;
    let fonts = p.fonts;
    let dot_color = rgba(rgb.0, rgb.1, rgb.2, 1.0);
    let r_dot = 5.0 * s;
    let cy = it.top + line_h / 2.0;
    if collapsed {
        let cx = w / 2.0;
        p.fill_round(
            px_rect(cx - r_dot, cy - r_dot, cx + r_dot, cy + r_dot),
            r_dot,
            dot_color,
        );
        return;
    }
    let cx = 24.0 * s;
    p.fill_round(
        px_rect(cx - r_dot, cy - r_dot, cx + r_dot, cy + r_dot),
        r_dot,
        dot_color,
    );
    let label_rect = px_rect(44.0 * s, it.top, w - 12.0 * s, it.top + line_h);
    p.text_raw(&it.label, &fonts.body, label_rect, palette().text);
    let _ = PAD_DIP;
}

pub(super) fn paint_section(p: &mut Painter, it: &Item, is_collapsed: bool, hot: bool, w: f32) {
    let (s, fonts, pal) = (p.scale, p.fonts, palette());
    if hot {
        p.fill_round(
            px_rect(8.0 * s, it.top + 2.0 * s, w - 8.0 * s, it.bottom - 2.0 * s),
            5.0 * s,
            pal.hover,
        );
    }
    let fg = if hot { pal.text } else { pal.text_muted };
    p.text(
        &it.label,
        &fonts.header,
        px_rect(16.0 * s, it.top, w - 32.0 * s, it.bottom),
        fg,
    );
    let chevron = if is_collapsed { "\u{E76C}" } else { "\u{E70D}" };
    p.text(
        chevron,
        &fonts.icons,
        px_rect(w - 28.0 * s, it.top, w - 8.0 * s, it.bottom),
        fg,
    );
}

pub(super) fn paint_toggle(
    p: &mut Painter,
    w: f32,
    h: f32,
    list_h: f32,
    hot: bool,
    collapsed: bool,
) {
    let (s, fonts, pal) = (p.scale, p.fonts, palette());
    p.fill(px_rect(0.0, list_h, w, list_h + 1.0), pal.divider);
    let pad = 6.0 * s;
    let band = px_rect(pad, list_h + 3.0 * s, w - pad, h - 3.0 * s);
    if hot {
        p.fill_round(band, 5.0 * s, pal.hover);
    }
    let glyph_str = if collapsed { "\u{E8A0}" } else { "\u{E89F}" };
    if collapsed {
        p.text(glyph_str, &fonts.icons, band, pal.text_muted);
    } else {
        let icon_rect = px_rect(14.0 * s, list_h, 40.0 * s, h);
        p.text(glyph_str, &fonts.icons, icon_rect, pal.text_muted);
        p.text(
            "Collapse sidebar",
            &fonts.header,
            px_rect(44.0 * s, list_h, w - 12.0 * s, h),
            pal.text_muted,
        );
    }
}
