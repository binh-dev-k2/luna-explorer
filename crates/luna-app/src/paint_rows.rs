//! Details-view rows (and the shared row background), drawn into the list surface.

use std::collections::HashMap;
use std::ops::Range;

use crate::columns::{columns, Col, Columns};
use crate::group_view::VRow;
use crate::icons::IconCache;
use crate::selection::Selection;
use crate::thumb_store::has_own_icon;
use luna_core::list::CloudState;
use luna_core::thumbs::Want;
use luna_core::{path, FileEntry};
use luna_render::{px_rect, rgba, RectF};
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap1, D2D1_INTERPOLATION_MODE_LINEAR};

pub struct RowStyle<'a> {
    pub view: crate::layout::View,
    pub grid: crate::grid::GridGeom,
    pub row_h: f32,
    pub width: f32,
    /// Folder the entries live in (thumbnails and per-file icons need full paths).
    pub dir: &'a str,
    pub selection: &'a Selection,
    pub hover: Option<usize>,
    /// Folder row under a drag (drop destination).
    pub drop: Option<usize>,
    /// Row being renamed and its text field.
    pub edit: Option<(usize, &'a crate::textfield::FieldView)>,
    /// Items for the virtual Recycle Bin view, when active.
    pub recycle: Option<&'a [luna_core::recycle::RecycleItem]>,
    pub vrows: Option<&'a [VRow]>,
    pub dir_sizes: Option<&'a HashMap<String, u64>>,
    pub item_tags: Option<&'a EntryTags>,
    pub git_badges: Option<&'a HashMap<String, luna_core::git::GitBadge>>,
}

/// Tag colors indexed by lowercase entry name for the active directory.
pub type EntryTags = HashMap<String, Vec<(u8, u8, u8)>>;

impl RowStyle<'_> {
    /// The file's own icon (`.exe`, `.lnk`…) at `px`, once the worker produced it.
    pub fn own_icon(
        &self,
        p: &Painter,
        icons: &IconCache,
        e: &FileEntry,
        px: f32,
    ) -> Option<ID2D1Bitmap1> {
        if e.is_dir || self.dir == crate::home::HOME || !has_own_icon(e.ext()) {
            return None;
        }
        let full = path::join(self.dir, &e.name);
        icons
            .thumbs
            .get(p.dc, &full, e.modified, px.round() as u32, Want::Icon)
    }
}

/// Draws `bmp` into `dest` using bilinear filtering (1:1 pixel-matched for cell thumbnails).
pub fn draw(p: &Painter, bmp: &ID2D1Bitmap1, dest: RectF) {
    // SAFETY: Bitmap was created on this context's device; `dest` is a local.
    unsafe {
        p.dc.DrawBitmap(
            bmp,
            Some(&raw const dest),
            1.0,
            D2D1_INTERPOLATION_MODE_LINEAR,
            None,
            None,
        );
    }
}

pub fn rows(
    p: &mut Painter,
    icons: &IconCache,
    entries: &[FileEntry],
    range: Range<usize>,
    st: &RowStyle,
) {
    if let Some(items) = st.recycle {
        crate::recycle::paint_rows(p, icons, items, entries, range, st);
        return;
    }
    let c = columns(st.width, p.scale);
    if let Some(vrows) = st.vrows {
        for vr in range {
            let Some(vr_item) = vrows.get(vr) else { break };
            let top = vr as f32 * st.row_h;
            match vr_item {
                VRow::Header {
                    label,
                    count,
                    collapsed,
                    ..
                } => crate::group_view::paint_header(
                    p,
                    top,
                    top + st.row_h,
                    st.width,
                    label,
                    *count,
                    *collapsed,
                ),
                VRow::Item(i) => {
                    if let Some(e) = entries.get(*i) {
                        paint_detail_row(p, icons, e, *i, vr, &c, st);
                    }
                }
                VRow::GridRow(items) => {
                    for (col, &i) in items.iter().enumerate() {
                        if let Some(e) = entries.get(i) {
                            crate::grid::paint_tile(p, icons, e, i, vr, col, st);
                        }
                    }
                }
            }
        }
        return;
    }
    if st.view == crate::layout::View::Grid {
        crate::grid::paint_rows(p, icons, entries, range, st);
        return;
    }
    for i in range {
        let Some(e) = entries.get(i) else { break };
        paint_detail_row(p, icons, e, i, i, &c, st);
    }
}

pub fn detail_row_hit((lx, y_in_row): (f32, f32), (list_w, row_h, s): (f32, f32, f32)) -> bool {
    lx >= 6.0 * s
        && lx < (list_w - 18.0 * s).max(6.0 * s)
        && y_in_row >= 1.5 * s
        && y_in_row < row_h - 1.5 * s
}

fn paint_detail_row(
    p: &mut Painter,
    icons: &IconCache,
    e: &FileEntry,
    i: usize,
    row_slot: usize,
    c: &Columns,
    st: &RowStyle,
) {
    let s = p.scale;
    let fonts = p.fonts;
    let pal = palette();
    let top = row_slot as f32 * st.row_h;
    let bottom = top + st.row_h;
    let band = px_rect(6.0 * s, top + 1.5 * s, st.width - 8.0 * s, bottom - 1.5 * s);
    row_band(p, band, i, st);
    if st.selection.contains(i) && st.selection.focus == Some(i) {
        p.fill_round(
            px_rect(6.0 * s, top + 9.0 * s, 9.0 * s, bottom - 9.0 * s),
            1.5 * s,
            pal.accent,
        );
    }
    let icon = 16.0 * s;
    let iy = top + (st.row_h - icon) / 2.0;
    let dest = px_rect(c.icon_x, iy, c.icon_x + icon, iy + icon);
    if st.dir.eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL) {
        let glyph = if e.is_dir { "\u{E8CE}" } else { "\u{E968}" };
        crate::paint::paint_glyph(p, dest, glyph, pal.accent);
    } else {
        match st
            .own_icon(p, icons, e, icon)
            .or_else(|| icons.get(p.dc, e))
        {
            Some(bmp) => draw(p, &bmp, dest),
            None => crate::paint::paint_glyph(
                p,
                dest,
                crate::paint::entry_glyph(e),
                crate::paint::icon_color(e),
            ),
        }
    }
    if crate::display::opts().cloud_status {
        paint_cloud_badge(
            p,
            e.cloud_state(),
            px_rect(
                c.icon_x + 7.0 * s,
                iy + 7.0 * s,
                c.icon_x + 19.0 * s,
                iy + 19.0 * s,
            ),
        );
    }
    let name_color = if e.is_hidden() {
        pal.text_muted
    } else {
        pal.text
    };
    match st.edit {
        Some((ei, view)) if ei == i => {
            let r = px_rect(
                c.name.0 - 6.0 * s,
                top + 3.0 * s,
                c.name.1,
                bottom - 3.0 * s,
            );
            crate::paint::field(p, r, view);
        }
        _ => {
            let badge = st
                .git_badges
                .and_then(|m| m.get(&e.name.to_lowercase()))
                .copied();
            let badge_reserve = if badge.is_some() { 24.0 * s } else { 0.0 };
            p.text_raw(
                crate::display::shown_name(&e.name, e.is_dir),
                &fonts.body,
                px_rect(
                    c.name.0,
                    top,
                    (c.name.1 - badge_reserve).max(c.name.0 + 20.0 * s),
                    bottom,
                ),
                name_color,
            );
            if let Some(b) = badge {
                let br = px_rect(
                    c.name.1 - 20.0 * s,
                    top + (st.row_h - 16.0 * s) / 2.0,
                    c.name.1 - 4.0 * s,
                    top + (st.row_h + 16.0 * s) / 2.0,
                );
                paint_git_badge(p, b, br);
            }
        }
    }
    for &(col, (x0, x1)) in &c.cols {
        if col == Col::Tags {
            if let Some(tags) = st.item_tags.and_then(|m| m.get(&e.name.to_lowercase())) {
                let mut dx = x0 + 4.0 * s;
                let r = 4.0 * s;
                let cy = (top + bottom) / 2.0;
                for &(cr, cg, cb) in tags {
                    if dx + 2.0 * r > x1 {
                        break;
                    }
                    p.fill_round(
                        px_rect(dx, cy - r, dx + 2.0 * r, cy + r),
                        r,
                        luna_render::rgba(cr, cg, cb, 1.0),
                    );
                    dx += 11.0 * s;
                }
            }
            continue;
        }
        let is_network = st.dir.eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL);
        let text = if col == Col::Size && is_network {
            String::new()
        } else if col == Col::Type && is_network {
            if e.is_dir {
                "Network share".to_owned()
            } else {
                "Network device".to_owned()
            }
        } else if col == Col::Size && e.is_dir {
            st.dir_sizes
                .and_then(|m| m.get(&e.name.to_lowercase()))
                .copied()
                .map(luna_core::format::bytes)
                .unwrap_or_default()
        } else {
            col.value(e)
        };
        if text.is_empty() {
            continue;
        }
        let font = if col.right_aligned() {
            &fonts.body_right
        } else {
            &fonts.body
        };
        let rect = px_rect(x0, top, x1, bottom);
        if col == Col::Type {
            p.text(&text, font, rect, pal.text_muted);
        } else {
            p.text_raw(&text, font, rect, pal.text_muted);
        }
    }
}

/// Background of row/tile `i`: drop destination, selection, hover, zebra stripe or grid card.
pub fn row_band(p: &Painter, band: RectF, i: usize, st: &RowStyle) {
    let (pal, s, fx) = (palette(), p.scale, luna_ui::palette::effects());
    let grid = st.view == crate::layout::View::Grid;
    let radius = if grid { 8.0 } else { 5.0 } * s;
    if st.drop == Some(i) {
        p.fill_round(band, radius, pal.selected);
        let w = 1.5 * s;
        let inset = px_rect(
            band.left + w / 2.0,
            band.top + w / 2.0,
            band.right - w / 2.0,
            band.bottom - w / 2.0,
        );
        p.stroke_round(inset, radius, pal.accent, w);
    } else if st.selection.contains(i) {
        p.fill_round(band, radius, pal.selected);
    } else if st.hover == Some(i) {
        p.fill_round(band, radius, pal.hover);
    } else if fx && grid {
        p.draw_card(band, radius, pal.card, pal.stroke);
    } else if fx && i % 2 == 1 {
        p.fill_round(band, radius, pal.row_alt);
    }
}

/// Compact OneDrive status badge (`CloudOnly` cloud or `AlwaysPinned` checkmark).
pub(crate) fn paint_cloud_badge(p: &mut Painter, state: CloudState, rect: RectF) {
    let pal = palette();
    let (glyph, color) = match state {
        CloudState::None => return,
        CloudState::CloudOnly => ("\u{E753}", pal.accent),
        CloudState::AlwaysPinned => ("\u{E930}", rgba(16, 185, 129, 1.0)),
    };
    p.fill_round(rect, 4.0 * p.scale, pal.base);
    p.text_raw(glyph, &p.fonts.icons, rect, color);
}

/// Compact Git status badge (`M`, `A`, `?`, `!`, `D`, `I`).
pub(crate) fn paint_git_badge(p: &mut Painter, badge: luna_core::git::GitBadge, rect: RectF) {
    use luna_core::git::GitBadge;
    let pal = palette();
    let (ch, color) = match badge {
        GitBadge::Modified => ("M", rgba(245, 158, 11, 1.0)),
        GitBadge::Added => ("A", rgba(16, 185, 129, 1.0)),
        GitBadge::Untracked => ("?", rgba(59, 130, 246, 1.0)),
        GitBadge::Conflict => ("!", rgba(239, 68, 68, 1.0)),
        GitBadge::Deleted => ("D", rgba(239, 68, 68, 1.0)),
        GitBadge::Ignored => ("I", pal.text_muted),
    };
    p.fill_round(rect, 4.0 * p.scale, pal.card);
    p.text(ch, &p.fonts.header_center, rect, color);
}
