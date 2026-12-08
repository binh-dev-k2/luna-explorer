//! Fast-scroll thumbnail deferral: suppresses new thumbnail requests above ~1 screen / 0.25s,
//! cancels stale off-screen queue items, and resumes 120 ms after scrolling settles.

use super::*;
use crate::thumb_store::{cache_key, has_thumbnail};
use luna_core::thumbs::Want;
use std::collections::{HashSet, VecDeque};
use std::ops::Range;

/// One-shot timer firing 120 ms after scrolling slows or stops.
pub(super) const THUMB_SETTLE_TIMER: usize = 0x4C55;
const THUMB_SETTLE_MS: u32 = 120;
const SPEED_WINDOW_MS: u64 = 250;

#[derive(Default)]
pub(super) struct ScrollPace {
    samples: VecDeque<(Instant, f32)>,
    win_dist: f32,
    last_target: f32,
    need_buffer_fill: bool,
    pub dir: i8,
    pub fast: bool,
}

impl ScrollPace {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Updates sliding-window velocity and direction; returns `true` above ~1 screen / 0.25 s.
    pub fn on_scroll(&mut self, now: Instant, next_target: f32, screen_h: f32) -> bool {
        let delta = next_target - self.last_target;
        self.last_target = next_target;
        if delta.abs() < 0.5 {
            return self.fast;
        }
        self.dir = if delta > 0.0 { 1 } else { -1 };
        let window = Duration::from_millis(SPEED_WINDOW_MS);
        while let Some(&(t, d)) = self.samples.front() {
            if now.saturating_duration_since(t) <= window {
                break;
            }
            self.samples.pop_front();
            self.win_dist = (self.win_dist - d).max(0.0);
        }
        let mag = delta.abs();
        self.samples.push_back((now, mag));
        self.win_dist += mag;
        if self.win_dist > (screen_h * 0.85).max(1.0) {
            self.fast = true;
        }
        self.fast
    }

    pub fn on_settle(&mut self) {
        self.fast = false;
        self.win_dist = 0.0;
        self.samples.clear();
        self.need_buffer_fill = true;
    }

    pub fn take_buffer_fill(&mut self) -> bool {
        std::mem::take(&mut self.need_buffer_fill)
    }
}

/// Visible rows plus 1 screen ahead in scroll direction (`dir >= 0` downward, `< 0` upward).
pub(super) fn thumb_settle_rows(
    vis: Range<usize>,
    total_rows: usize,
    screen_rows: usize,
    dir: i8,
) -> Range<usize> {
    if vis.is_empty() || total_rows == 0 {
        return 0..0;
    }
    let start = vis.start.min(total_rows);
    let end = vis.end.min(total_rows);
    if dir >= 0 {
        start..end.saturating_add(screen_rows).min(total_rows)
    } else {
        start.saturating_sub(screen_rows)..end
    }
}

impl App {
    pub(super) fn on_mouse_wheel(&mut self, x: f32, y: f32, wparam: WPARAM) -> Result<bool> {
        let mut pt = POINT {
            x: x as i32,
            y: y as i32,
        };
        // SAFETY: Converting a local point for our own window.
        let _ = unsafe { ScreenToClient(self.hwnd, &raw mut pt) };
        let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
        if self.settings_open {
            self.settings_wheel(delta)?;
            return Ok(true);
        }
        if self.tool_wheel(pt.x as f32, pt.y as f32, delta)? {
            return Ok(true);
        }
        if self.filter_popup_wheel(pt.x as f32, pt.y as f32, delta)?
            || self.tasks_wheel(pt.x as f32, pt.y as f32, delta)?
        {
            return Ok(true);
        }
        if (pt.y as f32) < self.scene.tabs_h() as f32 {
            self.scroll_tabs_by(-(f32::from(delta) / 120.0 * 96.0 * self.scene.scale))?;
            return Ok(true);
        }
        if self.preview_wheel(pt.x as f32, pt.y as f32, delta) {
            return Ok(true);
        }
        if pt.x < self.scene.sidebar_w as i32 {
            let step = f32::from(delta) / 120.0 * WHEEL_ROWS * 32.0 * self.scene.scale;
            self.side_scroll -= step;
            self.rebuild_sidebar();
            self.side_hover = None;
            self.paint_sidebar()?;
            self.request_frame();
            return Ok(true);
        }
        self.focus_pane_at(pt.x as f32, pt.y as f32)?;
        // SAFETY: Reads synchronous modifier state alongside the message key-state bit.
        let ctrl =
            (wparam.0 & MK_CONTROL) != 0 || unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } < 0;
        if ctrl && self.view == crate::layout::View::Grid && !self.is_home() && !self.is_recycle() {
            let cur = crate::display::opts().thumb_size as i32;
            let step = i32::from(delta) / 120 * 16;
            let next = (cur + step).clamp(
                i32::from(crate::grid::MIN_THUMB_DIP),
                i32::from(crate::grid::MAX_THUMB_DIP),
            ) as u16;
            self.set_thumb_size(next, true)?;
            return Ok(true);
        }
        if self.miller_wheel(pt.x as f32 - self.scene.list_x() as f32, delta)? {
            return Ok(true);
        }
        let step_px = -f32::from(delta) / 120.0 * WHEEL_ROWS * self.vp.row_h;
        let from = self.scene.pane_visual_offset(self.vp.offset);
        let to = self.vp.clamp(self.vp.target + step_px);
        if (to - from).abs() < 0.5 && !self.vp.is_animating() {
            if self.scroll_pace.fast {
                // SAFETY: Push back the settle timer when wheeling against top/bottom clamp.
                unsafe { SetTimer(Some(self.hwnd), THUMB_SETTLE_TIMER, THUMB_SETTLE_MS, None) };
            }
            return Ok(true);
        }
        if luna_ui::viewport::smooth_scroll() && (to - from).abs() >= 1.0 {
            self.scene.queue_wheel_anim(from, to);
            self.vp.jump_to(to);
        } else {
            self.start_animation();
            self.vp.scroll_by(step_px);
        }
        self.note_scroll_changed();
        self.request_frame();
        Ok(true)
    }

    /// Records a scroll change, defers new thumbnails on fast scroll, and cancels off-screen work.
    pub(super) fn note_scroll_changed(&mut self) {
        let fast = self
            .scroll_pace
            .on_scroll(Instant::now(), self.vp.target, self.vp.height);
        self.icons.thumbs.set_defer_thumbs(fast);
        if fast {
            // SAFETY: One-shot timer on our own window; re-armed while fast scrolling continues.
            unsafe { SetTimer(Some(self.hwnd), THUMB_SETTLE_TIMER, THUMB_SETTLE_MS, None) };
            self.retain_thumbs_in_rows(0..0);
        }
    }

    pub(super) fn reset_scroll_pace(&mut self) {
        self.scroll_pace.reset();
        self.icons.thumbs.set_defer_thumbs(false);
        // SAFETY: Cancels any pending fast-scroll settle timer on navigation/reset.
        let _ = unsafe { KillTimer(Some(self.hwnd), THUMB_SETTLE_TIMER) };
    }

    /// Fires 120 ms after fast scroll stops/slows: restores 1-screen buffer & requests visible + 1 screen ahead.
    pub(super) fn on_thumb_settle_timer(&mut self) -> Result<()> {
        // SAFETY: Cancels our one-shot settle timer cleanly.
        let _ = unsafe { KillTimer(Some(self.hwnd), THUMB_SETTLE_TIMER) };
        self.scroll_pace.on_settle();
        self.icons.thumbs.set_defer_thumbs(false);
        self.request_frame();
        if self.is_home() || self.is_recycle() || self.is_columns_view() {
            return Ok(());
        }
        let zone = self.directional_thumb_rows();
        self.retain_thumbs_in_rows(zone.clone());
        self.enqueue_settled_items_for_rows(zone);
        self.send_thumb_requests();
        Ok(())
    }

    fn directional_thumb_rows(&self) -> Range<usize> {
        let vis = self.vp.visible_rows();
        let screen = ((self.vp.height / self.vp.row_h.max(1.0)).ceil() as usize).max(1);
        thumb_settle_rows(vis, self.vp.count, screen, self.scroll_pace.dir)
    }

    fn retain_thumbs_in_rows(&self, rows: Range<usize>) {
        if self.view != crate::layout::View::Grid || self.is_home() || self.is_recycle() {
            return;
        }
        let g = self.grid();
        let px = luna_core::thumbs::pack_box(g.thumb_w.round() as u32, g.thumb_h.round() as u32);
        let mut keep = HashSet::new();
        for vr in rows {
            for idx in self.entry_indices_in_vrow(vr) {
                if let Some(e) = self.model.entries.get(idx) {
                    if !e.is_dir && has_thumbnail(e.ext()) {
                        let full = path::join(&self.model.path, &e.name);
                        keep.insert(cache_key(&full, e.modified, px, Want::Thumb));
                    }
                }
            }
        }
        self.icons.thumbs.forget_pending_except(&keep);
        self.worker_retain(keep);
    }

    fn enqueue_settled_items_for_rows(&self, rows: Range<usize>) {
        let vis = self.vp.visible_rows();
        let is_grid = self.view == crate::layout::View::Grid;
        let allow_thumbs = is_grid && crate::display::opts().thumbnails;
        let g = self.grid();
        let thumb_px =
            luna_core::thumbs::pack_box(g.thumb_w.round() as u32, g.thumb_h.round() as u32);
        let icon_px = if is_grid {
            g.icon_px.round() as u32
        } else {
            (18.0 * self.scene.scale).round() as u32
        };
        // Queue ahead rows first and visible rows last so LIFO worker pops visible first.
        for vr in rows.clone().filter(|r| !vis.contains(r)) {
            self.enqueue_vrow_items(vr, allow_thumbs, thumb_px, icon_px);
        }
        for vr in vis.clone().filter(|r| rows.contains(r)) {
            self.enqueue_vrow_items(vr, allow_thumbs, thumb_px, icon_px);
        }
    }

    fn enqueue_vrow_items(&self, vr: usize, allow_thumbs: bool, thumb_px: u32, icon_px: u32) {
        for idx in self.entry_indices_in_vrow(vr) {
            let Some(e) = self.model.entries.get(idx) else {
                continue;
            };
            if e.is_dir {
                continue;
            }
            let ext = e.ext();
            if allow_thumbs && has_thumbnail(ext) {
                let full = path::join(&self.model.path, &e.name);
                self.icons
                    .thumbs
                    .ensure_queued(&full, e.modified, thumb_px, Want::Thumb);
            } else if crate::thumb_store::has_own_icon(ext) {
                let full = path::join(&self.model.path, &e.name);
                self.icons
                    .thumbs
                    .ensure_queued(&full, e.modified, icon_px, Want::Icon);
            }
        }
    }

    fn entry_indices_in_vrow(&self, vr: usize) -> Vec<usize> {
        let special = self.is_home() || self.is_recycle();
        if let Some(gl) =
            self.view2
                .active_groups(self.view, special, self.model.searching.is_some())
        {
            return match gl.rows.get(vr) {
                Some(crate::group_view::VRow::GridRow(v)) => v.clone(),
                Some(crate::group_view::VRow::Item(i)) => vec![*i],
                _ => Vec::new(),
            };
        }
        if self.view != crate::layout::View::Grid {
            return (vr < self.model.entries.len())
                .then_some(vr)
                .into_iter()
                .collect();
        }
        let cols = self.grid().cols.max(1);
        let n = self.model.entries.len();
        let s = (vr * cols).min(n);
        let e = ((vr + 1) * cols).min(n);
        (s..e).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{thumb_settle_rows, ScrollPace};
    use std::time::{Duration, Instant};

    #[test]
    fn fast_scroll_triggers_over_one_screen_per_quarter_sec() {
        let t0 = Instant::now();
        let mut p = ScrollPace::default();
        assert!(!p.on_scroll(t0, 400.0, 800.0));
        assert!(p.on_scroll(t0 + Duration::from_millis(80), 900.0, 800.0));
        assert_eq!(p.dir, 1);
        p.on_settle();
        assert!(!p.fast);
        // Slow scroll (each step <= screen over >250ms intervals) stays un-deferred.
        assert!(!p.on_scroll(t0 + Duration::from_millis(400), 1300.0, 800.0));
        assert!(!p.on_scroll(t0 + Duration::from_millis(700), 1700.0, 800.0));
    }

    #[test]
    fn settle_range_extends_one_screen_in_scroll_direction() {
        assert_eq!(thumb_settle_rows(10..16, 100, 6, 1), 10..22);
        assert_eq!(thumb_settle_rows(10..16, 100, 6, -1), 4..16);
        assert_eq!(thumb_settle_rows(2..8, 100, 6, -1), 0..8);
    }
}
