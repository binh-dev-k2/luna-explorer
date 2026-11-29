//! Grid ("large icons") view: tiles laid out in rows so the existing row virtualization,
//! scrolling and surface trimming work unchanged (one virtual row = one line of tiles).

use std::ops::Range;

use crate::icons::IconCache;
use crate::paint::RowStyle;
use luna_core::FileEntry;
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;

const TILE_W_DIP: f32 = 116.0;
const TILE_H_DIP: f32 = 120.0;
const ICON_DIP: f32 = 56.0;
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
            let icon = ICON_DIP * s;
            let ix = x0 + (g.tile_w - icon) / 2.0;
            let iy = y0 + 12.0 * s;
            if let Some(bmp) = icons.get_large(p.dc, e) {
                let dest = px_rect(ix, iy, ix + icon, iy + icon);
                // SAFETY: Bitmap was created on this context's device; `dest` is a local.
                unsafe {
                    p.dc.DrawBitmap(
                        &bmp,
                        Some(&raw const dest),
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        None,
                        None,
                    )
                };
            }
            let color = if e.is_hidden() {
                pal.text_muted
            } else {
                pal.text
            };
            let ty = iy + icon + 6.0 * s;
            if let Some((_, view)) = st.edit.filter(|(ei, _)| *ei == i) {
                let r = px_rect(x0 + 4.0 * s, ty, x0 + g.tile_w - 4.0 * s, ty + 26.0 * s);
                crate::paint::field(p, r, view);
                continue;
            }
            p.text(
                &e.name,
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
