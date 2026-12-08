//! Rubber-band selection: drag from empty space to select everything the box touches
//! (Ctrl toggles against the previous selection). The list scrolls when the pointer leaves it.

use std::collections::HashSet;

use super::*;
use crate::grid::GridGeom;
use crate::layout::View;
use luna_render::px_rect;

pub(super) const RUBBER_SCROLL_TIMER: usize = 0x4C52;
const RUBBER_SCROLL_MS: u32 = 40;

pub(super) struct Rubber {
    /// Start point in content coordinates (list x, scrolled y).
    x0: f32,
    y0: f32,
    /// Last pointer position in client pixels (for timer auto-scroll).
    last_x: f32,
    last_y: f32,
    timer_on: bool,
    /// Selection before the drag (Ctrl toggles against it).
    base: HashSet<usize>,
    ctrl: bool,
}

/// Items a content-space box `(x0, y0, x1, y1)` touches.
pub(super) fn items_in(
    view: View,
    grid: GridGeom,
    row_h: f32,
    n: usize,
    vrows: Option<&[crate::group_view::VRow]>,
    (x0, y0, x1, y1): (f32, f32, f32, f32),
) -> Vec<usize> {
    if view == View::Columns || n == 0 || y1 < 0.0 {
        return Vec::new();
    }
    let row = |y: f32, h: f32| (y.max(0.0) / h.max(1.0)) as usize;
    if let Some(vr) = vrows {
        if vr.is_empty() {
            return Vec::new();
        }
        let h = if view == View::Grid {
            grid.tile_h
        } else {
            row_h
        };
        let (r0, r1) = (row(y0, h), row(y1, h).min(vr.len() - 1));
        let cols = grid.cols.max(1);
        let col = |x: f32| (((x - grid.left).max(0.0)) / grid.tile_w.max(1.0)) as usize;
        let mut out = Vec::new();
        for (vr_idx, vr_item) in vr[r0..=r1].iter().enumerate() {
            let r = r0 + vr_idx;
            match vr_item {
                crate::group_view::VRow::Header { .. } => {}
                crate::group_view::VRow::Item(i) => out.push(*i),
                crate::group_view::VRow::GridRow(items) => {
                    let ry0 = r as f32 * grid.tile_h + grid.pad;
                    let ry1 = (r + 1) as f32 * grid.tile_h - grid.pad;
                    if x1 >= grid.left && y1 >= ry0 && y0 < ry1 {
                        let (c0, c1) = (col(x0), col(x1).min(cols - 1));
                        for c in c0..=c1 {
                            let cx0 = grid.left + c as f32 * grid.tile_w + grid.pad;
                            let cx1 = grid.left + (c + 1) as f32 * grid.tile_w - grid.pad;
                            if x1 >= cx0 && x0 < cx1 {
                                if let Some(&idx) = items.get(c) {
                                    out.push(idx);
                                }
                            }
                        }
                    }
                }
            }
        }
        return out;
    }
    match view {
        View::Details => {
            let (a, b) = (row(y0, row_h), row(y1, row_h).min(n - 1));
            (a..=b).filter(|&i| i < n).collect()
        }
        View::Grid => {
            let cols = grid.cols.max(1);
            let col = |x: f32| (((x - grid.left).max(0.0)) / grid.tile_w.max(1.0)) as usize;
            let (c0, c1) = (col(x0), col(x1).min(cols - 1));
            if x1 < grid.left || c0 >= cols {
                return Vec::new();
            }
            let (r0, r1) = (row(y0, grid.tile_h), row(y1, grid.tile_h));
            let mut out = Vec::new();
            for r in r0..=r1 {
                let ry0 = r as f32 * grid.tile_h + grid.pad;
                let ry1 = (r + 1) as f32 * grid.tile_h - grid.pad;
                if y1 < ry0 || y0 >= ry1 {
                    continue;
                }
                for c in c0..=c1 {
                    let cx0 = grid.left + c as f32 * grid.tile_w + grid.pad;
                    let cx1 = grid.left + (c + 1) as f32 * grid.tile_w - grid.pad;
                    let i = r * cols + c;
                    if i < n && x1 >= cx0 && x0 < cx1 {
                        out.push(i);
                    }
                }
            }
            out
        }
        View::Columns => Vec::new(),
    }
}

/// Combines the pre-drag selection `base` with rubber-band `hits` (Ctrl computes symmetric diff).
pub(super) fn combine_selection(base: &HashSet<usize>, hits: &[usize], ctrl: bool) -> Vec<usize> {
    if !ctrl {
        return hits.to_vec();
    }
    let hit_set: HashSet<usize> = hits.iter().copied().collect();
    let mut out: Vec<usize> = base.difference(&hit_set).copied().collect();
    out.extend(hits.iter().copied().filter(|i| !base.contains(i)));
    out.sort_unstable();
    out
}

impl App {
    /// Press on empty list space: start a rubber band.
    pub(super) fn start_rubber(&mut self, x: f32, y: f32, ctrl: bool) {
        let (cx, cy) = self.content_point(x, y);
        self.rubber = Some(Rubber {
            x0: cx,
            y0: cy,
            last_x: x,
            last_y: y,
            timer_on: false,
            base: self.sel.indices().into_iter().collect(),
            ctrl,
        });
        // SAFETY: Capture the mouse for our window during the drag.
        unsafe { SetCapture(self.hwnd) };
    }

    fn content_point(&self, x: f32, y: f32) -> (f32, f32) {
        let lx = x - self.scene.list_x() as f32;
        let ly = y - self.scene.list_top() as f32 + self.vp.offset;
        (lx, ly)
    }

    fn set_rubber_timer(&mut self, on: bool) {
        let Some(r) = self.rubber.as_mut() else {
            return;
        };
        if r.timer_on == on {
            return;
        }
        r.timer_on = on;
        if on {
            // SAFETY: Short-lived timer on our own window while dragging outside the list.
            unsafe { SetTimer(Some(self.hwnd), RUBBER_SCROLL_TIMER, RUBBER_SCROLL_MS, None) };
        } else {
            // SAFETY: Stopping our own rubber-band scroll timer.
            let _ = unsafe { KillTimer(Some(self.hwnd), RUBBER_SCROLL_TIMER) };
        }
    }

    fn apply_rubber(&mut self, x: f32, y: f32) -> Result<()> {
        let top = self.scene.list_top() as f32;
        let bottom = top + self.vp.height;
        let step = self.vp.row_h;
        let outside = y < top || y > bottom;
        if y < top {
            self.vp.scroll_by(-step);
            self.vp.jump_to(self.vp.target);
        } else if y > bottom {
            self.vp.scroll_by(step);
            self.vp.jump_to(self.vp.target);
        }
        self.set_rubber_timer(outside);
        let (cx, cy) = self.content_point(x, y);
        let (view, grid, row_h, n) = (
            self.view,
            self.grid(),
            self.vp.row_h,
            self.model.entries.len(),
        );
        let special = self.is_home() || self.is_recycle();
        let (rect, wanted) = {
            let Some(r) = &mut self.rubber else {
                return Ok(());
            };
            r.last_x = x;
            r.last_y = y;
            let rect = (r.x0.min(cx), r.y0.min(cy), r.x0.max(cx), r.y0.max(cy));
            let searching = self.model.searching.is_some();
            let vrows = self
                .view2
                .active_groups(view, special, searching)
                .map(|g| g.rows.as_slice());
            let hits = items_in(view, grid, row_h, n, vrows, rect);
            let wanted = combine_selection(&r.base, &hits, r.ctrl);
            (rect, wanted)
        };
        let focus = wanted.last().copied();
        self.paint_rubber(rect)?;
        self.change_selection(
            |s| {
                s.reset(n);
                for i in wanted {
                    s.toggle(i);
                }
                if focus.is_some() {
                    s.focus = focus;
                }
            },
            None,
        )
    }

    /// Mouse move while banding. Returns `false` when no band is active.
    pub(super) fn rubber_to(&mut self, x: f32, y: f32) -> Result<bool> {
        if self.rubber.is_none() {
            return Ok(false);
        }
        self.apply_rubber(x, y)?;
        Ok(true)
    }

    /// Periodic auto-scroll while pointer is held above or below the list.
    pub(super) fn on_rubber_timer(&mut self) -> Result<()> {
        let Some((x, y)) = self.rubber.as_ref().map(|r| (r.last_x, r.last_y)) else {
            // SAFETY: Defensive cleanup if timer fires after band ended.
            let _ = unsafe { KillTimer(Some(self.hwnd), RUBBER_SCROLL_TIMER) };
            return Ok(());
        };
        let top = self.scene.list_top() as f32;
        let bottom = top + self.vp.height;
        if y >= top && y <= bottom {
            self.set_rubber_timer(false);
            return Ok(());
        }
        self.apply_rubber(x, y)
    }

    fn paint_rubber(&mut self, (x0, y0, x1, y1): (f32, f32, f32, f32)) -> Result<()> {
        // Back to client coordinates, clipped to the list.
        let lx = self.scene.list_x() as f32;
        let lw = self.scene.list_w() as f32;
        let top = self.scene.list_top() as f32;
        let off = self.vp.offset;
        let cy0 = (y0 - off + top).max(top);
        let cy1 = (y1 - off + top).min(top + self.vp.height);
        let cx0 = (x0 + lx).max(lx);
        let cx1 = (x1 + lx).min(lx + lw);
        if cy1 <= cy0 || cx1 <= cx0 {
            return self
                .scene
                .paint_popup(&self.gpu, &self.fonts, None, &|_, _, _| {});
        }
        let (w, h) = ((cx1 - cx0).ceil() as u32, (cy1 - cy0).ceil() as u32);
        let paint = |p: &mut luna_ui::Painter, w: f32, h: f32| {
            let pal = luna_ui::theme::palette();
            let fill = luna_render::Color {
                a: 0.18,
                ..pal.accent
            };
            p.fill(px_rect(0.0, 0.0, w, h), fill);
            p.stroke_round(px_rect(0.5, 0.5, w - 0.5, h - 0.5), 0.0, pal.accent, 1.0);
        };
        self.scene.paint_popup(
            &self.gpu,
            &self.fonts,
            Some((cx0, cy0, w.max(1), h.max(1))),
            &paint,
        )
    }

    fn finish_rubber(&mut self, release_capture: bool) -> Result<()> {
        let Some(r) = self.rubber.take() else {
            return Ok(());
        };
        if r.timer_on {
            // SAFETY: Stopping our own rubber-band scroll timer.
            let _ = unsafe { KillTimer(Some(self.hwnd), RUBBER_SCROLL_TIMER) };
        }
        if release_capture {
            // SAFETY: Releasing our own capture.
            let _ = unsafe { ReleaseCapture() };
        }
        self.scene
            .paint_popup(&self.gpu, &self.fonts, None, &|_, _, _| {})?;
        if crate::quicklook::is_open() {
            self.quicklook_follow();
        }
        self.request_frame_ok()
    }

    /// Mouse up: finish the band. Returns `false` when none was active.
    pub(super) fn end_rubber(&mut self) -> Result<bool> {
        if self.rubber.is_none() {
            return Ok(false);
        }
        self.finish_rubber(true)?;
        Ok(true)
    }

    /// Capture lost or cancelled: clear the band without touching capture.
    pub(super) fn cancel_rubber(&mut self) -> Result<()> {
        self.finish_rubber(false)
    }
}

#[cfg(test)]
mod tests {
    use super::{combine_selection, items_in};
    use crate::grid::GridGeom;
    use crate::layout::View;
    use std::collections::HashSet;

    #[test]
    fn details_rows_and_grid_tiles_in_a_box() {
        let g = GridGeom::new(1000.0, 1.0, crate::grid::DEFAULT_THUMB_DIP);
        assert_eq!(
            items_in(View::Details, g, 32.0, 10, None, (0.0, 40.0, 500.0, 100.0)),
            vec![1, 2, 3]
        );
        assert_eq!(
            items_in(View::Details, g, 32.0, 3, None, (0.0, 0.0, 10.0, 900.0)),
            vec![0, 1, 2],
            "clamped to the item count"
        );
        let (x0, x1) = (g.left + g.tile_w * 0.5, g.left + g.tile_w * 1.5);
        let hits = items_in(View::Grid, g, 32.0, 20, None, (x0, 0.0, x1, g.tile_h * 1.2));
        assert_eq!(hits, vec![0, 1, g.cols, g.cols + 1]);
        assert!(
            items_in(View::Grid, g, 32.0, 20, None, (0.0, 0.0, 2.0, 5.0)).is_empty(),
            "margin"
        );
        let gap_x = g.left + g.tile_w;
        assert!(
            items_in(
                View::Grid,
                g,
                32.0,
                20,
                None,
                (gap_x - 2.0, 10.0, gap_x + 2.0, 40.0)
            )
            .is_empty(),
            "inter-card horizontal gap"
        );
    }

    #[test]
    fn ctrl_drag_toggles_against_base_selection() {
        let base: HashSet<usize> = [1, 3, 5].into_iter().collect();
        assert_eq!(combine_selection(&base, &[2, 3, 4], false), vec![2, 3, 4]);
        assert_eq!(combine_selection(&base, &[2, 3, 4], true), vec![1, 2, 4, 5]);
        assert_eq!(
            combine_selection(&base, &[1, 3, 5], true),
            Vec::<usize>::new()
        );
        assert_eq!(combine_selection(&base, &[7, 9], true), vec![1, 3, 5, 7, 9]);
    }
}
