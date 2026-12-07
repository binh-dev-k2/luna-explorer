//! Miller columns (View::Columns): layout, hit testing and Direct2D rendering of
//! horizontal folder columns plus an inline preview column on the right.

use crate::icons::IconCache;
use crate::layout::row_height_px;
use crate::paint_rows::draw;
use crate::preview_pane::PaneInfo;
use luna_core::FileEntry;
use luna_render::{push_offset_x, px_rect, restore_transform};
use luna_ui::theme::palette;
use luna_ui::Painter;

pub const COL_W_DIP: f32 = 220.0;
pub const PREVIEW_MIN_DIP: f32 = 260.0;

pub struct ColView<'a> {
    pub entries: &'a [FileEntry],
    pub selected: Option<usize>,
    pub scroll: f32,
    pub active: bool,
    pub hover: Option<usize>,
    pub loading: bool,
}

pub fn preview_width(col_count: usize, col_w: f32, list_w: f32, s: f32) -> f32 {
    let min_pw = (PREVIEW_MIN_DIP * s).round();
    (list_w - col_count as f32 * col_w).max(min_pw)
}

pub fn total_width(col_count: usize, col_w: f32, preview_w: f32) -> f32 {
    col_count as f32 * col_w + preview_w
}

pub fn ensure_col_visible(
    active: usize,
    col_count: usize,
    col_w: f32,
    preview_w: f32,
    view_w: f32,
    h_scroll: f32,
) -> f32 {
    let total = total_width(col_count, col_w, preview_w);
    let max_s = (total - view_w).max(0.0);
    let left = active as f32 * col_w;
    let right = if active + 1 >= col_count {
        total
    } else {
        (active + 2) as f32 * col_w
    };
    let mut s = h_scroll.clamp(0.0, max_s);
    if right > s + view_w {
        s = (right - view_w).clamp(0.0, max_s);
    }
    if left < s {
        s = left.clamp(0.0, max_s);
    }
    s
}

pub fn hit_at(
    lx: f32,
    ly: f32,
    h_scroll: f32,
    col_w: f32,
    row_h: f32,
    cols: &[(f32, usize)],
) -> Option<(usize, Option<usize>)> {
    if lx < 0.0 || ly < 0.0 || col_w <= 0.0 || row_h <= 0.0 {
        return None;
    }
    let col = ((lx + h_scroll) / col_w) as usize;
    let &(scroll, n) = cols.get(col)?;
    let y = ly + scroll;
    let row = (y / row_h) as usize;
    Some((col, (row < n).then_some(row)))
}

pub fn paint(
    p: &mut Painter,
    icons: &IconCache,
    cols: &[ColView],
    h_scroll: f32,
    preview: &PaneInfo,
    width: f32,
    height: f32,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let col_w = (COL_W_DIP * s).round();
    let row_h = row_height_px(crate::display::opts().density, s);
    let pw = preview_width(cols.len(), col_w, width, s);
    p.fill(px_rect(0.0, 0.0, width, height), pal.base);
    for (ci, col) in cols.iter().enumerate() {
        let x0 = ci as f32 * col_w - h_scroll;
        let x1 = x0 + col_w;
        if x1 <= 0.0 || x0 >= width {
            continue;
        }
        p.push_clip(px_rect(x0.max(0.0), 0.0, x1.min(width), height));
        if col.entries.is_empty() {
            let msg = if col.loading {
                "Loading\u{2026}"
            } else {
                "This folder is empty"
            };
            p.text(
                msg,
                &fonts.body,
                px_rect(x0 + 12.0 * s, 12.0 * s, x1 - 12.0 * s, 38.0 * s),
                pal.text_muted,
            );
        } else {
            let first = (col.scroll / row_h).floor().max(0.0) as usize;
            let last = ((col.scroll + height) / row_h).ceil().max(0.0) as usize;
            for i in first..last.min(col.entries.len()) {
                let e = &col.entries[i];
                let top = i as f32 * row_h - col.scroll;
                let bot = top + row_h;
                let band = px_rect(x0 + 4.0 * s, top + 1.5 * s, x1 - 5.0 * s, bot - 1.5 * s);
                if col.selected == Some(i) {
                    let fill = if col.active {
                        pal.selected
                    } else {
                        pal.card_hover
                    };
                    p.fill_round(band, 5.0 * s, fill);
                    if col.active {
                        p.fill_round(
                            px_rect(x0 + 4.0 * s, top + 7.0 * s, x0 + 7.0 * s, bot - 7.0 * s),
                            1.5 * s,
                            pal.accent,
                        );
                    }
                } else if col.hover == Some(i) {
                    p.fill_round(band, 5.0 * s, pal.hover);
                }
                let icon = 16.0 * s;
                let iy = top + (row_h - icon) / 2.0;
                let dest = px_rect(x0 + 10.0 * s, iy, x0 + 10.0 * s + icon, iy + icon);
                match icons.get(p.dc, e) {
                    Some(bmp) => draw(p, &bmp, dest),
                    None => crate::paint::paint_glyph(
                        p,
                        dest,
                        crate::paint::entry_glyph(e),
                        crate::paint::icon_color(e),
                    ),
                }
                let text_right = if e.is_dir {
                    x1 - 24.0 * s
                } else {
                    x1 - 8.0 * s
                };
                p.text_raw(
                    crate::display::shown_name(&e.name, e.is_dir),
                    &fonts.body,
                    px_rect(x0 + 32.0 * s, top, text_right, bot),
                    if e.is_hidden() {
                        pal.text_muted
                    } else {
                        pal.text
                    },
                );
                if e.is_dir {
                    p.text(
                        "\u{E76C}",
                        &fonts.icons,
                        px_rect(x1 - 22.0 * s, top, x1 - 6.0 * s, bot),
                        pal.text_muted,
                    );
                }
            }
        }
        p.pop_clip();
        p.fill(px_rect(x1 - 1.0, 0.0, x1, height), pal.divider);
    }
    let px = cols.len() as f32 * col_w - h_scroll;
    if px < width {
        let orig = push_offset_x(p.dc, px);
        p.push_clip(px_rect(0.0, 0.0, (width - px).max(0.0), height));
        crate::preview_pane::paint(p, icons, preview, pw, height);
        p.pop_clip();
        restore_transform(p.dc, orig);
    }
}

#[cfg(test)]
mod tests {
    use super::{ensure_col_visible, hit_at};

    #[test]
    fn maps_column_hits_and_horizontal_scroll() {
        let h = hit_at(
            250.0,
            40.0,
            0.0,
            220.0,
            32.0,
            &[(0.0, 5), (32.0, 4), (0.0, 2)],
        );
        assert_eq!(h, Some((1, Some(2))));
        assert_eq!(
            hit_at(
                700.0,
                40.0,
                0.0,
                220.0,
                32.0,
                &[(0.0, 1), (0.0, 1), (0.0, 1)]
            ),
            None,
            "preview column click returns None"
        );
        let s = ensure_col_visible(2, 3, 220.0, 260.0, 700.0, 0.0);
        assert!(s >= 220.0);
        assert_eq!(ensure_col_visible(0, 3, 220.0, 260.0, 700.0, s), 0.0);
    }
}
