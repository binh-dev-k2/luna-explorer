//! Compositor scroll animations (`IDCompositionAnimation`), range trimming, and row coalescing.

use super::*;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionAnimation, IDCompositionDesktopDevice,
};

pub(super) const WHEEL_ANIM_SECS: f32 = 0.14;

impl Scene {
    /// Returns current visual scroll offset (evaluating any active DComp wheel animation).
    pub fn pane_visual_offset(&self, fallback: f32) -> f32 {
        let Some(a) = self.pane.active_anim else {
            return fallback;
        };
        let t = a.started.elapsed().as_secs_f32() / a.dur.max(0.001);
        if t < 1.0 {
            eval_cubic_ease_out(a.from, a.to, t)
        } else {
            fallback
        }
    }

    /// Records a mouse-wheel compositor transition `(from -> to)` applied on next frame commit.
    pub fn queue_wheel_anim(&mut self, from: f32, to: f32) {
        self.pane.pending_anim = Some((from, to));
    }

    /// Applies vertical scroll offset or binds a compositor animation when `pending_anim` is queued.
    pub fn apply_scroll_offset(&mut self, gpu: &GpuDevice, offset: f32) -> Result<()> {
        if let Some((from, to)) = self.pane.pending_anim {
            let from_y = -from.round();
            let to_y = -to.round();
            if (to_y - from_y).abs() >= 1.0 {
                let anim = build_ease_out_anim(&gpu.dcomp, from_y, to_y, WHEEL_ANIM_SECS)?;
                // SAFETY: Binding a live DComp animation created on `gpu.dcomp` to our own visual.
                unsafe { self.pane.content.SetOffsetY(&anim)? };
                self.pane.active_anim = Some(pane::WheelAnim {
                    started: Instant::now(),
                    from,
                    to,
                    dur: WHEEL_ANIM_SECS,
                });
                return Ok(());
            }
        }
        if let Some(a) = self.pane.active_anim {
            if a.started.elapsed().as_secs_f32() < a.dur && (a.to - offset).abs() < 0.5 {
                return Ok(());
            }
        }
        self.pane.active_anim = None;
        self.pane.pending_anim = None;
        // SAFETY: Integer offsets keep text crisp on our own visual.
        unsafe { self.pane.content.SetOffsetY2(-offset.round()) }
    }

    /// Paints newly needed rows (>= 1 screen buffer when settled), trims past 3 screens, and scrolls.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_list(
        &mut self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        icons: &IconCache,
        entries: &[FileEntry],
        vp: &Viewport,
        style: &RowStyle,
        fast_scroll: bool,
    ) -> Result<usize> {
        let mut need = vp.visible_rows();
        if let Some((from, _)) = self.pane.pending_anim {
            let mut from_vp = vp.clone();
            from_vp.offset = from;
            let from_vis = from_vp.visible_rows();
            if !from_vis.is_empty() && !need.is_empty() {
                need = need.start.min(from_vis.start)..need.end.max(from_vis.end);
            }
        }
        let (margin, slack) = scroll_margins(vp);
        let paint_margin = if fast_scroll { 1 } else { margin };
        let mut painted = 0;
        let want = need.start.saturating_sub(paint_margin)..(need.end + paint_margin).min(vp.count);
        let covered = (need.is_empty() || !self.pane.valid.is_empty())
            && self.pane.valid.start <= want.start
            && self.pane.valid.end >= want.end;
        if !covered {
            for range in missing_ranges(&self.pane.valid, &want) {
                painted += range.len();
                self.paint_row_range(fonts, icons, entries, range, style)?;
            }
            self.pane.valid = if self.pane.valid.is_empty()
                || self.pane.valid.end < want.start
                || self.pane.valid.start > want.end
            {
                want
            } else {
                self.pane.valid.start.min(want.start)..self.pane.valid.end.max(want.end)
            };
        }
        if !self.pane.valid.is_empty()
            && (need.start.saturating_sub(self.pane.valid.start) > slack
                || self.pane.valid.end.saturating_sub(need.end) > slack)
        {
            let target = need.start.saturating_sub(slack)..(need.end + slack).min(vp.count);
            let trimmed = trim_valid_range(&self.pane.valid, &target);
            self.pane.valid = trimmed.clone();
            if !trimmed.is_empty() {
                let keep = self.rows_rect(vp.row_h, &trimmed);
                // SAFETY: Trimming our own surface to the retained painted rows.
                unsafe { self.pane.surface.Trim(Some(&[keep]))? };
            }
        }
        self.apply_scroll_offset(gpu, vp.offset)?;
        Ok(painted)
    }

    /// Coalesces virtual row indices into one contiguous span and paints in ONE `BeginDraw`/`EndDraw`.
    pub fn repaint_rows(
        &mut self,
        fonts: &Fonts,
        icons: &IconCache,
        entries: &[FileEntry],
        vrows: &[usize],
        style: &RowStyle,
    ) -> Result<()> {
        let Some(span) = coalesce_span(vrows, &self.pane.valid) else {
            return Ok(());
        };
        self.paint_row_range(fonts, icons, entries, span, style)
    }
}

pub(super) fn eval_cubic_ease_out(from: f32, to: f32, t01: f32) -> f32 {
    let u = t01.clamp(0.0, 1.0);
    let f = 1.0 - (1.0 - u).powi(3);
    from + (to - from) * f
}

pub(super) fn build_ease_out_anim(
    dc: &IDCompositionDesktopDevice,
    from: f32,
    to: f32,
    dur: f32,
) -> Result<IDCompositionAnimation> {
    let dist = to - from;
    let d2 = dur * dur;
    let d3 = d2 * dur;
    // SAFETY: Creating and populating an `IDCompositionAnimation` on this live device.
    unsafe {
        let anim = dc.CreateAnimation()?;
        anim.AddCubic(0.0, from, 3.0 * dist / dur, -3.0 * dist / d2, dist / d3)?;
        anim.End(f64::from(dur), to)?;
        Ok(anim)
    }
}

/// Pre-paints at least 1 screen on each side, trimming only when exceeding 3 screens.
pub(super) fn scroll_margins(vp: &Viewport) -> (usize, usize) {
    let screen = ((vp.height / vp.row_h.max(1.0)).ceil() as usize).max(1);
    (screen, screen * 3)
}

/// Shrinks `valid` to `target` without ever claiming unpainted rows are valid.
pub(super) fn trim_valid_range(valid: &Range<usize>, target: &Range<usize>) -> Range<usize> {
    let start = valid.start.max(target.start);
    let end = valid.end.min(target.end);
    if start < end {
        start..end
    } else {
        0..0
    }
}

/// Coalesces dirty virtual row indices inside `valid` into one contiguous `start..end` span.
pub(super) fn coalesce_span(vrows: &[usize], valid: &Range<usize>) -> Option<Range<usize>> {
    let mut min_r = usize::MAX;
    let mut max_r = 0usize;
    let mut any = false;
    for &r in vrows {
        if valid.contains(&r) {
            min_r = min_r.min(r);
            max_r = max_r.max(r);
            any = true;
        }
    }
    any.then_some(min_r..(max_r + 1))
}

#[cfg(test)]
mod tests {
    use super::{coalesce_span, scroll_margins, trim_valid_range};
    use luna_ui::viewport::Viewport;

    #[test]
    fn trim_never_expands_unpainted_rows() {
        assert_eq!(trim_valid_range(&(60..145), &(85..159)), 85..145);
        assert_eq!(trim_valid_range(&(100..200), &(20..120)), 100..120);
        assert_eq!(trim_valid_range(&(0..40), &(80..120)), 0..0);
    }

    #[test]
    fn coalesces_unordered_rows_into_single_span() {
        assert_eq!(coalesce_span(&[5, 2, 2, 4, 99], &(1..10)), Some(2..6));
        assert_eq!(coalesce_span(&[0, 12], &(2..8)), None);
        assert_eq!(coalesce_span(&[], &(0..10)), None);
    }

    #[test]
    fn scroll_buffer_at_least_one_screen_and_trims_after_three() {
        let vp = Viewport::new(150.0, 200, 750.0);
        assert_eq!(scroll_margins(&vp), (5, 15));
    }
}
