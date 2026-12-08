//! Painting for the sidebar rail, items, and drive bars.

use super::{is_current, list_height, tag_rows, Item, ItemKind, SideHit};
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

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
        if let ItemKind::PageBar { active, total } = it.kind {
            let r = px_rect(
                10.0 * s,
                it.top + 2.0 * s,
                w - 10.0 * s,
                it.bottom - 2.0 * s,
            );
            p.fill_round(r, 5.0 * s, pal.card);
            let prev_r = px_rect(r.left, r.top, r.left + 26.0 * s, r.bottom);
            let next_r = px_rect(r.right - 26.0 * s, r.top, r.right, r.bottom);
            if hover == Some(SideHit::PagePrev) {
                p.fill_round(prev_r, 4.0 * s, pal.hover);
            } else if hover == Some(SideHit::PageNext) {
                p.fill_round(next_r, 4.0 * s, pal.hover);
            }
            p.text("\u{E76B}", &fonts.icons, prev_r, pal.text_muted);
            p.text("\u{E76C}", &fonts.icons, next_r, pal.text_muted);
            let label = format!("{} ({}/{})", it.label, active + 1, total);
            p.text(
                &label,
                &fonts.header_center,
                px_rect(prev_r.right, r.top, next_r.left, r.bottom),
                pal.text,
            );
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
        let (g, gly, lbl) = (
            px_rect(14.0 * s, it.top, 40.0 * s, it.top + line_h),
            tag_rows::glyph(&it.kind),
            px_rect(44.0 * s, it.top, w - 12.0 * s, it.top + line_h),
        );
        let icon_color = if it.missing || it.kind == ItemKind::NewTag {
            palette().text_disabled
        } else {
            palette().accent
        };
        p.text(gly, &fonts.icons, g, icon_color);
        if matches!(it.kind, ItemKind::Pinned | ItemKind::Favorite { .. }) {
            let fg = if it.missing {
                palette().text_disabled
            } else {
                palette().text
            };
            p.text_raw(&it.label, &fonts.body, lbl, fg);
        } else {
            let tc = if it.kind == ItemKind::NewTag {
                palette().text_muted
            } else {
                palette().text
            };
            p.text(&it.label, &fonts.body, lbl, tc);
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
}
