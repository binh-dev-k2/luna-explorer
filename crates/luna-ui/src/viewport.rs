//! Pure scrolling math for a fixed-row-height virtual list. All units are physical pixels.

use std::cell::Cell;
use std::ops::Range;

/// Exponential smoothing rate (per second) used for animated scrolling.
const SMOOTHING_PER_SEC: f32 = 24.0;
/// Distance (px) under which an animation snaps to its target.
const SNAP_PX: f32 = 0.75;

thread_local! {
    static SMOOTH_SCROLL: Cell<bool> = const { Cell::new(true) };
}

/// Whether scrolling animates smoothly on vsync or jumps instantaneously.
pub fn smooth_scroll() -> bool {
    SMOOTH_SCROLL.get()
}

pub fn set_smooth_scroll(on: bool) {
    SMOOTH_SCROLL.set(on);
}

#[derive(Clone, Debug, PartialEq)]
pub struct Viewport {
    pub row_h: f32,
    pub count: usize,
    /// Visible height of the list area.
    pub height: f32,
    /// Current scroll offset from the top of the content.
    pub offset: f32,
    /// Offset the animation is heading to.
    pub target: f32,
}

impl Viewport {
    pub fn new(row_h: f32, count: usize, height: f32) -> Self {
        Self {
            row_h,
            count,
            height,
            offset: 0.0,
            target: 0.0,
        }
    }

    pub fn content_height(&self) -> f32 {
        self.count as f32 * self.row_h
    }

    pub fn max_offset(&self) -> f32 {
        (self.content_height() - self.height).max(0.0)
    }

    pub fn clamp(&self, value: f32) -> f32 {
        value.clamp(0.0, self.max_offset())
    }

    /// Re-clamps offsets after the row height, count or height changed.
    pub fn reclamp(&mut self) {
        self.offset = self.clamp(self.offset);
        self.target = self.clamp(self.target);
    }

    /// Queues an animated scroll by `delta` pixels (or jumps immediately when disabled).
    pub fn scroll_by(&mut self, delta: f32) {
        self.target = self.clamp(self.target + delta);
        if !smooth_scroll() {
            self.offset = self.target;
        }
    }

    /// Jumps immediately (no animation), e.g. while dragging the scrollbar.
    pub fn jump_to(&mut self, value: f32) {
        let v = self.clamp(value);
        self.offset = v;
        self.target = v;
    }

    pub fn is_animating(&self) -> bool {
        (self.target - self.offset).abs() > f32::EPSILON
    }

    /// Advances the animation by `dt` seconds. Returns `true` while still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        let diff = self.target - self.offset;
        if diff.abs() <= SNAP_PX {
            self.offset = self.target;
            return false;
        }
        let k = 1.0 - (-dt.max(0.0) * SMOOTHING_PER_SEC).exp();
        self.offset += diff * k;
        true
    }

    /// Rows intersecting the visible area.
    pub fn visible_rows(&self) -> Range<usize> {
        if self.count == 0 || self.row_h <= 0.0 {
            return 0..0;
        }
        let first = (self.offset / self.row_h).floor().max(0.0) as usize;
        let last = ((self.offset + self.height) / self.row_h).ceil().max(0.0) as usize;
        first.min(self.count)..last.min(self.count)
    }

    /// Visible rows extended by `margin` rows on each side (pre-rendered for smooth scrolling).
    pub fn wanted_rows(&self, margin: usize) -> Range<usize> {
        let v = self.visible_rows();
        v.start.saturating_sub(margin)..(v.end + margin).min(self.count)
    }

    /// Row under a y coordinate measured from the top of the list area.
    pub fn row_at(&self, y: f32) -> Option<usize> {
        if y < 0.0 || y >= self.height || self.row_h <= 0.0 {
            return None;
        }
        let idx = ((self.offset + y) / self.row_h).floor() as usize;
        (idx < self.count).then_some(idx)
    }

    /// Sets the animation target so `row` is fully visible (no-op when it already is).
    pub fn ensure_visible(&mut self, row: usize) {
        let top = row as f32 * self.row_h;
        let bottom = top + self.row_h;
        if top < self.target {
            self.target = self.clamp(top);
        } else if bottom > self.target + self.height {
            self.target = self.clamp(bottom - self.height);
        }
        if !smooth_scroll() {
            self.offset = self.target;
        }
    }

    /// Jumps so `row` is centered inside the viewport (or clamps neatly near ends).
    pub fn center_on(&mut self, row: usize) {
        let top = row as f32 * self.row_h;
        if self.height <= 0.0 || self.row_h <= 0.0 {
            self.ensure_visible(row);
            return;
        }
        let ideal = top - (self.height - self.row_h) * 0.5;
        self.jump_to(ideal);
    }

    /// Rows that fit in one page (at least 1).
    pub fn page_rows(&self) -> usize {
        ((self.height / self.row_h).floor() as usize).max(1)
    }
}

/// Parts of `want` that are not covered by `have`. Disjoint ranges return `want` whole.
pub fn missing_ranges(have: &Range<usize>, want: &Range<usize>) -> Vec<Range<usize>> {
    if want.is_empty() {
        return Vec::new();
    }
    if have.is_empty() || have.end <= want.start || have.start >= want.end {
        return vec![want.clone()];
    }
    let mut out = Vec::with_capacity(2);
    if want.start < have.start {
        out.push(want.start..have.start);
    }
    if have.end < want.end {
        out.push(have.end..want.end);
    }
    out
}

/// Scrollbar thumb `(height, y)` within a track as tall as the viewport.
pub fn thumb_geometry(vp: &Viewport, min_h: f32) -> (f32, f32) {
    let track = vp.height.max(1.0);
    let content = vp.content_height().max(track);
    let h = (track * track / content).clamp(min_h.min(track), track);
    let max_off = vp.max_offset();
    let y = if max_off > 0.0 {
        (vp.offset / max_off) * (track - h)
    } else {
        0.0
    };
    (h, y)
}

#[cfg(test)]
mod tests {
    use super::{missing_ranges, Viewport};

    fn vp() -> Viewport {
        Viewport::new(28.0, 100_000, 560.0)
    }

    #[test]
    fn clamps_offsets_to_content() {
        let mut v = vp();
        v.jump_to(-50.0);
        assert_eq!(v.offset, 0.0);
        v.jump_to(1e12);
        assert_eq!(v.offset, 100_000.0 * 28.0 - 560.0);
        let mut small = Viewport::new(28.0, 3, 560.0);
        small.jump_to(100.0);
        assert_eq!(small.offset, 0.0);
    }

    #[test]
    fn visible_and_wanted_rows() {
        let mut v = vp();
        assert_eq!(v.visible_rows(), 0..20);
        v.jump_to(28.0 * 10.0 + 5.0);
        assert_eq!(v.visible_rows(), 10..31);
        assert_eq!(v.wanted_rows(5), 5..36);
        v.jump_to(v.max_offset());
        assert_eq!(v.wanted_rows(50).end, 100_000);
    }

    #[test]
    fn animation_converges_and_snaps() {
        let mut v = vp();
        v.scroll_by(280.0);
        assert!(v.is_animating());
        let mut frames = 0;
        while v.step(1.0 / 144.0) {
            frames += 1;
            assert!(frames < 1000, "animation never settled");
        }
        assert_eq!(v.offset, 280.0);
        assert!(!v.is_animating());
    }

    #[test]
    fn row_hit_testing() {
        let mut v = vp();
        v.jump_to(14.0);
        assert_eq!(v.row_at(0.0), Some(0));
        assert_eq!(v.row_at(14.0), Some(1));
        assert_eq!(v.row_at(-1.0), None);
        assert_eq!(v.row_at(560.0), None);
    }

    #[test]
    fn ensure_visible_scrolls_minimally() {
        let mut v = vp();
        v.ensure_visible(5);
        assert_eq!(v.target, 0.0);
        v.ensure_visible(25);
        assert_eq!(v.target, 26.0 * 28.0 - 560.0);
        v.jump_to(v.target);
        v.ensure_visible(2);
        assert_eq!(v.target, 56.0);
        v.center_on(50);
        assert!((v.offset - (50.0 * 28.0 - (560.0 - 28.0) * 0.5)).abs() < 0.01);
    }

    #[test]
    fn missing_range_cases() {
        assert_eq!(missing_ranges(&(0..0), &(5..10)), vec![5..10]);
        assert_eq!(
            missing_ranges(&(5..10), &(5..10)),
            Vec::<std::ops::Range<usize>>::new()
        );
        assert_eq!(missing_ranges(&(5..10), &(8..15)), vec![10..15]);
        assert_eq!(missing_ranges(&(5..10), &(0..7)), vec![0..5]);
        assert_eq!(missing_ranges(&(5..10), &(0..15)), vec![0..5, 10..15]);
        assert_eq!(missing_ranges(&(0..5), &(20..30)), vec![20..30]);
        assert!(missing_ranges(&(0..5), &(3..3)).is_empty());
    }
}
