//! Sidebar color-tag section and row drawing, split out to keep `sidebar.rs` compact.

use super::{Item, ItemKind, PAD_DIP};
use crate::layout::sidebar_dips;
use luna_core::places::{DriveKind, PlaceKind};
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
        ItemKind::Tag(..) => "\u{E8EC}",
        ItemKind::NewTag => "\u{E710}",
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
