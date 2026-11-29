//! Grid ("large icons") view: tiles laid out in rows so the existing row virtualization,
//! scrolling and surface trimming work unchanged (one virtual row = one line of tiles).

use std::ops::Range;

use crate::icons::IconCache;
use crate::paint::RowStyle;
use crate::paint_rows::draw;
use crate::thumb_store::has_thumbnail;
use luna_core::thumbs::Want;
use luna_core::{path, FileEntry};
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

const TILE_W_DIP: f32 = 116.0;
const TILE_H_DIP: f32 = 128.0;
const ICON_DIP: f32 = 56.0;
/// Box a thumbnail is fitted into (the icon sits centred in it).
const THUMB_W_DIP: f32 = 96.0;
const THUMB_H_DIP: f32 = 68.0;
const EDGE_DIP: f32 = 12.0;
/// Height of two caption lines under a tile.
const LABEL_DIP: f32 = 34.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridGeom {
    pub cols: usize,
    pub tile_w: f32,
    pub tile_h: f32,
    pub left: f32,
}

impl GridGeom {
    /// Fits as many fixed-width tiles as possible into `width`, spreading leftover space.
    pub fn new(width: f32, s: f32) -> Self {
        let edge = EDGE_DIP * s;
        let base = TILE_W_DIP * s;
        let cols = (((width - 2.0 * edge) / base).floor() as usize).max(1);
        let tile_w = ((width - 2.0 * edge) / cols as f32).max(base * 0.8);
        Self {
            cols,
            tile_w,
            tile_h: (TILE_H_DIP * s).round(),
            left: edge,
        }
    }

    pub fn rows(&self, n: usize) -> usize {
        n.div_ceil(self.cols)
    }

    /// Item index at column position `x` in grid row `row`, if any.
    pub fn item_at(&self, row: usize, x: f32, n: usize) -> Option<usize> {
        if x < self.left {
            return None;
        }
        let col = ((x - self.left) / self.tile_w) as usize;
        let i = row * self.cols + col;
        (col < self.cols && i < n).then_some(i)
    }
}

/// Paints grid rows `rows` (each containing up to `cols` tiles).
pub fn paint_rows(
    p: &mut Painter,
    icons: &IconCache,
    entries: &[FileEntry],
    rows: Range<usize>,
    st: &RowStyle,
) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let g = st.grid;
    for row in rows {
        for col in 0..g.cols {
            let i = row * g.cols + col;
            let Some(e) = entries.get(i) else { return };
            let x0 = g.left + col as f32 * g.tile_w;
            let y0 = row as f32 * g.tile_h;
            let tile = px_rect(
                x0 + 4.0 * s,
                y0 + 4.0 * s,
                x0 + g.tile_w - 4.0 * s,
                y0 + g.tile_h - 4.0 * s,
            );
            crate::paint::row_band(p, tile, i, st);
            let (bw, bh) = (THUMB_W_DIP * s, THUMB_H_DIP * s);
            let (bx, by) = (x0 + (g.tile_w - bw) / 2.0, y0 + 10.0 * s);
            match thumbnail(p, icons, e, st, bw) {
                Some(bmp) => fit(p, &bmp, (bx, by, bx + bw, by + bh)),
                None => {
                    let icon = ICON_DIP * s;
                    let (ix, iy) = (x0 + (g.tile_w - icon) / 2.0, by + (bh - icon) / 2.0);
                    if let Some(bmp) = st
                        .own_icon(p, icons, e, icon)
                        .or_else(|| icons.get_large(p.dc, e))
                    {
                        draw(p, &bmp, px_rect(ix, iy, ix + icon, iy + icon));
                    }
                }
            }
            let color = if e.is_hidden() {
                pal.text_muted
            } else {
                pal.text
            };
            let ty = by + bh + 6.0 * s;
            if let Some((_, view)) = st.edit.filter(|(ei, _)| *ei == i) {
                let r = px_rect(x0 + 4.0 * s, ty, x0 + g.tile_w - 4.0 * s, ty + 26.0 * s);
                crate::paint::field(p, r, view);
                continue;
            }
            p.text_raw(
                crate::display::shown_name(&e.name, e.is_dir),
                &fonts.caption,
                // Exactly two caption lines; the format trims the rest with an ellipsis.
                px_rect(
                    x0 + 8.0 * s,
                    ty,
                    x0 + g.tile_w - 8.0 * s,
                    ty + LABEL_DIP * s,
                ),
                color,
            );
        }
    }
}

/// Content thumbnail of a photo/video/PDF, once the worker produced it.
fn thumbnail(
    p: &Painter,
    icons: &IconCache,
    e: &FileEntry,
    st: &RowStyle,
    px: f32,
) -> Option<ID2D1Bitmap1> {
    if e.is_dir
        || st.dir == crate::home::HOME
        || !crate::display::opts().thumbnails
        || !has_thumbnail(&e.ext())
    {
        return None;
    }
    let full = path::join(st.dir, &e.name);
    icons
        .thumbs
        .get(p.dc, &full, e.modified, px.round() as u32, Want::Thumb)
}

/// Draws `bmp` scaled to fit the box (never enlarged), centred, with a hairline frame.
fn fit(p: &Painter, bmp: &ID2D1Bitmap1, (x0, y0, x1, y1): (f32, f32, f32, f32)) {
    // SAFETY: Reads the size of a bitmap we own.
    let size = unsafe { bmp.GetPixelSize() };
    let (w, h) = (size.width as f32, size.height as f32);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let k = ((x1 - x0) / w).min((y1 - y0) / h).min(1.0);
    let (dw, dh) = ((w * k).round(), (h * k).round());
    let (dx, dy) = (
        x0 + ((x1 - x0 - dw) / 2.0).round(),
        y0 + ((y1 - y0 - dh) / 2.0).round(),
    );
    let dest = px_rect(dx, dy, dx + dw, dy + dh);
    draw(p, bmp, dest);
    p.stroke_round(dest, 2.0 * p.scale, palette().divider, 1.0);
}

#[cfg(test)]
mod tests {
    use super::GridGeom;

    #[test]
    fn fits_columns_and_maps_items() {
        let g = GridGeom::new(1000.0, 1.0);
        assert_eq!(g.cols, 8);
        assert!(g.tile_w >= 116.0);
        assert_eq!(g.rows(17), 3);
        assert_eq!(g.item_at(1, g.left + g.tile_w * 2.5, 17), Some(10));
        assert_eq!(
            g.item_at(2, g.left + g.tile_w * 3.5, 17),
            None,
            "past the last item"
        );
        assert_eq!(g.item_at(0, 1.0, 17), None, "left margin");
        assert_eq!(GridGeom::new(50.0, 1.0).cols, 1);
    }
}
