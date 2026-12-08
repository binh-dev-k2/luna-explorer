//! One list pane's visuals. Split view keeps two; the focused one is `Scene::pane`.

use super::*;
use windows::Win32::Graphics::DirectComposition::IDCompositionDesktopDevice;

#[derive(Clone, Copy)]
pub(super) struct WheelAnim {
    pub started: Instant,
    pub from: f32,
    pub to: f32,
    pub dur: f32,
}

pub(super) struct ListPane {
    pub clip: IDCompositionVisual2,
    pub content: IDCompositionVisual2,
    pub surface: IDCompositionVirtualSurface,
    pub header: IDCompositionVisual2,
    pub thumb: IDCompositionVisual2,
    pub thumb_h: u32,
    pub thumb_pos: (i32, i32),
    pub notice: IDCompositionVisual2,
    pub valid: Range<usize>,
    pub custom_size: (u32, u32),
    pub active_anim: Option<WheelAnim>,
    pub pending_anim: Option<(f32, f32)>,
}

impl ListPane {
    pub fn new(dc: &IDCompositionDesktopDevice) -> Result<Self> {
        // SAFETY: Object creation on one live device; the content visual shows the surface.
        unsafe {
            let surface = dc.CreateVirtualSurface(
                1,
                1,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?;
            let (clip, content) = (dc.CreateVisual()?, dc.CreateVisual()?);
            content.SetContent(&surface)?;
            clip.AddVisual(&content, true, None::<&IDCompositionVisual>)?;
            Ok(Self {
                clip,
                content,
                surface,
                header: dc.CreateVisual()?,
                thumb: dc.CreateVisual()?,
                thumb_h: 0,
                thumb_pos: (i32::MIN, i32::MIN),
                notice: dc.CreateVisual()?,
                valid: 0..0,
                custom_size: (0, 0),
                active_anim: None,
                pending_anim: None,
            })
        }
    }

    /// Moves every visual of the pane off-screen (split closed).
    pub fn hide(&self) -> Result<()> {
        const OFF: f32 = -100_000.0;
        // SAFETY: Positioning our own visuals.
        unsafe {
            self.clip.SetOffsetX2(OFF)?;
            self.header.SetOffsetX2(OFF)?;
            self.thumb.SetOffsetX2(OFF)?;
            self.notice.SetOffsetX2(OFF)
        }
    }
}

impl Scene {
    /// Area between the sidebar and the preview pane.
    pub fn content_w(&self) -> u32 {
        self.width
            .saturating_sub(self.sidebar_w + self.preview_w)
            .max(1)
    }

    /// `(x, width)` of pane side 0 (left) or 1 (right), respecting saved `split_ratio_pct`.
    pub fn side_rect(&self, side: usize) -> (u32, u32) {
        let (x, w) = (self.sidebar_w, self.content_w());
        if !self.split {
            return (x, w);
        }
        let divider = (4.0 * self.scale).round().max(2.0) as u32;
        let ratio = f32::from(crate::display::opts().split_ratio_pct.clamp(25, 75)) / 100.0;
        let avail = w.saturating_sub(divider);
        let left = ((avail as f32 * ratio).round() as u32).min(avail.saturating_sub(1));
        if side == 0 {
            (x, left.max(1))
        } else {
            (x + left + divider, w.saturating_sub(left + divider).max(1))
        }
    }

    /// Hit-test region `(x0, x1)` for the draggable split divider.
    pub fn split_divider_hit(&self, x: f32) -> bool {
        if !self.split {
            return false;
        }
        let (rx, rw) = self.side_rect(0);
        let div_x = (rx + rw) as f32;
        let pad = 4.0 * self.scale;
        x >= div_x - pad && x <= div_x + 4.0 * self.scale + pad
    }

    /// Left edge of the focused pane.
    pub fn list_x(&self) -> u32 {
        self.side_rect(self.side).0
    }

    /// Width of the focused pane.
    pub fn list_w(&self) -> u32 {
        self.side_rect(self.side).1
    }

    /// Side under window x (split view), else the focused side.
    pub fn side_at(&self, x: f32) -> usize {
        if self.split && x >= self.side_rect(1).0 as f32 {
            1
        } else if self.split && x >= self.side_rect(0).0 as f32 {
            0
        } else {
            self.side
        }
    }

    /// Makes the other pane the focused one (visual swap only; the app swaps state).
    pub fn swap_panes(&mut self) -> Result<()> {
        let inner = &mut **self;
        std::mem::swap(&mut inner.pane, &mut inner.other);
        self.side = 1 - self.side;
        self.position_panes()
    }

    /// Places both panes for the current split state.
    pub(super) fn position_panes(&mut self) -> Result<()> {
        let top = self.list_top() as f32;
        for (pane, side) in [(&self.pane, self.side), (&self.other, 1 - self.side)] {
            if std::ptr::eq(pane, &self.other) && !self.split {
                pane.hide()?;
                continue;
            }
            let (x, w) = self.side_rect(side);
            let clip = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w as f32,
                bottom: self.list_height(),
            };
            // SAFETY: Positioning our own visuals.
            unsafe {
                pane.header.SetOffsetX2(x as f32)?;
                pane.header.SetOffsetY2(self.content_top() as f32)?;
                pane.clip.SetOffsetX2(x as f32)?;
                pane.clip.SetOffsetY2(top)?;
                pane.clip.SetClip2(&raw const clip)?;
            }
        }
        Ok(())
    }

    pub fn sync_thumb(&mut self, gpu: &GpuDevice, fonts: &Fonts, vp: &Viewport) -> Result<()> {
        let (h, y) = thumb_geometry(vp, MIN_THUMB_DIP * self.scale);
        let w = (SCROLLBAR_DIP * self.scale).round().max(2.0) as u32;
        let h_px = h.round().max(1.0) as u32;
        if self.pane.thumb_h != h_px {
            let surface = new_surface(gpu, w, h_px)?;
            draw_surface(&surface, full(w, h_px), palette().transparent, |dc| {
                let p = Painter::new(dc, fonts, self.scale)?;
                let r = luna_render::px_rect(0.0, 0.0, w as f32, h_px as f32);
                p.fill_round(r, w as f32 / 2.0, palette().thumb);
                Ok(())
            })?;
            // SAFETY: Attaching a surface from the same device.
            unsafe { self.pane.thumb.SetContent(&surface)? };
            self.pane.thumb_h = h_px;
        }
        let x = if vp.max_offset() > 0.0 {
            (self.list_x() + self.list_w()) as f32 - w as f32 - 3.0 * self.scale
        } else {
            -1000.0
        };
        let to_y = (self.list_top() as f32 + y).round();
        let pos = (x.round() as i32, to_y as i32);
        if let Some((from_off, to_off)) = self.pane.pending_anim.take() {
            let max_off = vp.max_offset();
            let track = (vp.height.max(1.0) - h).max(0.0);
            let y_of = |off: f32| {
                if max_off > 0.0 {
                    (self.list_top() as f32 + (off / max_off) * track).round()
                } else {
                    to_y
                }
            };
            let from_y = y_of(from_off);
            let dst_y = y_of(to_off);
            self.pane.thumb_pos = (pos.0, dst_y as i32);
            // SAFETY: Binding X offset and compositor animation for Y offset on our own thumb visual.
            unsafe {
                self.pane.thumb.SetOffsetX2(pos.0 as f32)?;
                if (dst_y - from_y).abs() >= 0.5 {
                    let anim = scroll::build_ease_out_anim(
                        &gpu.dcomp,
                        from_y,
                        dst_y,
                        scroll::WHEEL_ANIM_SECS,
                    )?;
                    self.pane.thumb.SetOffsetY(&anim)?;
                } else {
                    self.pane.thumb.SetOffsetY2(dst_y)?;
                }
            }
            return Ok(());
        }
        if pos != self.pane.thumb_pos {
            self.pane.thumb_pos = pos;
            // SAFETY: Moving our own visual.
            unsafe {
                self.pane.thumb.SetOffsetX2(pos.0 as f32)?;
                self.pane.thumb.SetOffsetY2(pos.1 as f32)?;
            }
        }
        Ok(())
    }

    pub(super) fn rows_rect(&self, row_h: f32, range: &Range<usize>) -> RECT {
        RECT {
            left: 0,
            top: (range.start as f32 * row_h).round() as i32,
            right: self.list_w() as i32,
            bottom: (range.end as f32 * row_h).round() as i32,
        }
    }

    pub fn valid_rows(&self) -> Range<usize> {
        self.pane.valid.clone()
    }

    /// `true` when `vp` is already covered by painted rows and does not need trimming yet.
    pub fn covers_scroll(&self, vp: &Viewport) -> bool {
        let need = vp.visible_rows();
        let (_, slack) = scroll::scroll_margins(vp);
        !self.pane.valid.is_empty()
            && self.pane.valid.start <= need.start
            && self.pane.valid.end >= need.end
            && need.start.saturating_sub(self.pane.valid.start) <= slack
            && self.pane.valid.end.saturating_sub(need.end) <= slack
    }

    pub fn paint_row_range(
        &self,
        fonts: &Fonts,
        icons: &IconCache,
        entries: &[FileEntry],
        range: Range<usize>,
        style: &RowStyle,
    ) -> Result<()> {
        crate::perf::record_rows(range.len());
        let r = self.rows_rect(style.row_h, &range);
        let area = DrawArea {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        };
        draw_surface(&self.pane.surface, area, palette().base, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint::rows(&mut p, icons, entries, range, style);
            Ok(())
        })
    }

    /// `true` when the list surface already matches the Miller custom-list viewport size.
    pub fn custom_surface_ready(&self) -> bool {
        let w = self.list_w();
        let h = (self.list_height().round() as u32).max(1);
        self.pane.custom_size == (w, h)
    }

    /// Repaints the entire list viewport (or `dirty_x` strip) directly for Miller columns.
    pub fn paint_custom_list<F>(
        &mut self,
        fonts: &Fonts,
        dirty_x: Option<(f32, f32)>,
        draw: F,
    ) -> Result<()>
    where
        F: FnOnce(&mut Painter, f32, f32),
    {
        self.pane.valid = 0..0;
        let w = self.list_w();
        let h = (self.list_height().round() as u32).max(1);
        let resized = self.pane.custom_size != (w, h);
        // SAFETY: Resizing and resetting offset on our own list surface/visual.
        unsafe {
            if resized {
                self.pane.surface.Resize(w, h)?;
                self.pane.custom_size = (w, h);
            }
            self.pane.content.SetOffsetY2(0.0)?;
        }
        let area = match dirty_x {
            Some((x0, x1)) if !resized => DrawArea {
                left: (x0.floor() as i32).max(0),
                top: 0,
                right: (x1.ceil() as i32).min(w as i32),
                bottom: h as i32,
            },
            _ => DrawArea {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h as i32,
            },
        };
        draw_surface(&self.pane.surface, area, palette().base, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            draw(&mut p, w as f32, h as f32);
            Ok(())
        })
    }
}
