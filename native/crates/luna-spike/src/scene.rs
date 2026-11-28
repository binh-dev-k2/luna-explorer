//! DirectComposition visual tree for the spike window.
//!
//! root
//!  ├─ list_clip (offset = header height, clipped to the list area)
//!  │   └─ list_content (virtual surface, offset = -scroll)   ← scrolling is a GPU transform
//!  ├─ header (surface)
//!  ├─ thumb  (tiny surface, moved by offset only)
//!  └─ overlay (F12 debug, optional)

use std::ops::Range;

use crate::paint::{self, Painter};
use luna_render::{draw_surface, DrawArea, GpuDevice};
use luna_ui::theme::{palette, Fonts, HEADER_DIP, SCROLLBAR_DIP};
use luna_ui::viewport::{missing_ranges, Viewport};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionSurface, IDCompositionTarget, IDCompositionVirtualSurface, IDCompositionVisual,
    IDCompositionVisual2,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};

const MIN_THUMB_DIP: f32 = 32.0;
const OVERLAY_DIP: (f32, f32) = (330.0, 132.0);

pub struct Scene {
    _target: IDCompositionTarget,
    _root: IDCompositionVisual2,
    list_clip: IDCompositionVisual2,
    list_content: IDCompositionVisual2,
    list_surface: IDCompositionVirtualSurface,
    header: IDCompositionVisual2,
    thumb: IDCompositionVisual2,
    thumb_surface: Option<(IDCompositionSurface, u32)>,
    overlay: IDCompositionVisual2,
    overlay_surface: Option<IDCompositionSurface>,
    valid: Range<usize>,
    pub width: u32,
    pub height: u32,
    pub header_h: u32,
    pub scale: f32,
}

impl Scene {
    pub fn new(gpu: &GpuDevice, hwnd: HWND) -> Result<Self> {
        let dc = &gpu.dcomp;
        // SAFETY: `hwnd` is a live top-level window owned by this thread.
        let target = unsafe { dc.CreateTargetForHwnd(hwnd, true) }?;
        // SAFETY: Plain object creation on a live DirectComposition device.
        let (root, list_clip, list_content, header, thumb, overlay) = unsafe {
            (
                dc.CreateVisual()?,
                dc.CreateVisual()?,
                dc.CreateVisual()?,
                dc.CreateVisual()?,
                dc.CreateVisual()?,
                dc.CreateVisual()?,
            )
        };
        // SAFETY: Initial 1x1 virtual surface; resized in `layout`.
        let list_surface = unsafe {
            dc.CreateVirtualSurface(
                1,
                1,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )
        }?;
        // SAFETY: Building the tree with visuals from the same device.
        unsafe {
            list_content.SetContent(&list_surface)?;
            list_clip.AddVisual(&list_content, true, None::<&IDCompositionVisual>)?;
            root.AddVisual(&list_clip, true, None::<&IDCompositionVisual>)?;
            root.AddVisual(&header, true, None::<&IDCompositionVisual>)?;
            root.AddVisual(&thumb, true, None::<&IDCompositionVisual>)?;
            root.AddVisual(&overlay, true, None::<&IDCompositionVisual>)?;
            target.SetRoot(&root)?;
        }
        Ok(Self {
            _target: target,
            _root: root,
            list_clip,
            list_content,
            list_surface,
            header,
            thumb,
            thumb_surface: None,
            overlay,
            overlay_surface: None,
            valid: 0..0,
            width: 0,
            height: 0,
            header_h: 0,
            scale: 1.0,
        })
    }

    /// Height of the scrolling list area in pixels.
    pub fn list_height(&self) -> f32 {
        self.height.saturating_sub(self.header_h) as f32
    }

    /// Rebuilds size-dependent surfaces after a resize or DPI change.
    pub fn layout(
        &mut self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        width: u32,
        height: u32,
        scale: f32,
        vp: &Viewport,
    ) -> Result<()> {
        self.width = width.max(1);
        self.height = height.max(1);
        self.scale = scale;
        self.header_h = (HEADER_DIP * scale).round() as u32;
        let content_h = (vp.content_height().ceil() as u32).max(1);
        let w = self.width as f32;
        let clip = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: w,
            bottom: self.list_height(),
        };
        // SAFETY: Resizing/positioning objects owned by this scene.
        unsafe {
            self.list_surface.Resize(self.width, content_h)?;
            self.list_clip.SetOffsetY2(self.header_h as f32)?;
            self.list_clip.SetClip2(&raw const clip)?;
        }
        self.valid = 0..0;
        self.paint_header(gpu, fonts)?;
        self.thumb_surface = None;
        Ok(())
    }

    fn paint_header(&self, gpu: &GpuDevice, fonts: &Fonts) -> Result<()> {
        let (w, h) = (self.width, self.header_h.max(1));
        // SAFETY: New surface on the live device.
        let surface = unsafe {
            gpu.dcomp.CreateSurface(
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )
        }?;
        let area = DrawArea {
            left: 0,
            top: 0,
            right: w as i32,
            bottom: h as i32,
        };
        draw_surface(&surface, area, palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint::header(&mut p, w as f32, h as f32);
            Ok(())
        })?;
        // SAFETY: Attaching a surface from the same device.
        unsafe { self.header.SetContent(&surface) }
    }

    /// Draws any rows newly needed around the viewport, trims the rest, and moves the content.
    /// Returns how many rows were painted.
    pub fn sync_list(
        &mut self,
        fonts: &Fonts,
        vp: &Viewport,
        margin: usize,
        selected: Option<usize>,
        hover: Option<usize>,
    ) -> Result<usize> {
        let want = vp.wanted_rows(margin);
        let mut painted = 0;
        for range in missing_ranges(&self.valid, &want) {
            painted += range.len();
            self.paint_rows(fonts, vp.row_h, range, selected, hover)?;
        }
        if self.valid != want {
            self.valid = want.clone();
            let keep = self.rows_rect(vp.row_h, &want);
            // SAFETY: Trimming to a rect inside the surface frees memory for off-screen rows.
            unsafe { self.list_surface.Trim(Some(&[keep]))? };
        }
        // SAFETY: Integer offsets keep text crisp (no bilinear resampling).
        unsafe { self.list_content.SetOffsetY2(-vp.offset.round())? };
        Ok(painted)
    }

    /// Repaints specific rows (selection/hover changes) if they are currently materialized.
    pub fn repaint_rows(
        &mut self,
        fonts: &Fonts,
        vp: &Viewport,
        rows: &[usize],
        selected: Option<usize>,
        hover: Option<usize>,
    ) -> Result<usize> {
        let mut painted = 0;
        for &row in rows {
            if self.valid.contains(&row) {
                self.paint_rows(fonts, vp.row_h, row..row + 1, selected, hover)?;
                painted += 1;
            }
        }
        Ok(painted)
    }

    fn rows_rect(&self, row_h: f32, range: &Range<usize>) -> RECT {
        RECT {
            left: 0,
            top: (range.start as f32 * row_h).round() as i32,
            right: self.width as i32,
            bottom: (range.end as f32 * row_h).round() as i32,
        }
    }

    fn paint_rows(
        &self,
        fonts: &Fonts,
        row_h: f32,
        range: Range<usize>,
        selected: Option<usize>,
        hover: Option<usize>,
    ) -> Result<()> {
        let r = self.rows_rect(row_h, &range);
        let area = DrawArea {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        };
        let surface: &IDCompositionSurface = &self.list_surface;
        let width = self.width as f32;
        draw_surface(surface, area, palette().base, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint::rows(&mut p, range, row_h, width, selected, hover);
            Ok(())
        })
    }

    /// Positions (and if needed re-creates) the scrollbar thumb.
    pub fn sync_thumb(&mut self, gpu: &GpuDevice, fonts: &Fonts, vp: &Viewport) -> Result<()> {
        let (h, y) = thumb_geometry(vp, MIN_THUMB_DIP * self.scale);
        let w = (SCROLLBAR_DIP * self.scale).round().max(2.0) as u32;
        let h_px = h.round().max(1.0) as u32;
        if self.thumb_surface.as_ref().map(|(_, sh)| *sh) != Some(h_px) {
            // SAFETY: New surface on the live device.
            let surface = unsafe {
                gpu.dcomp.CreateSurface(
                    w,
                    h_px,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_ALPHA_MODE_PREMULTIPLIED,
                )
            }?;
            let area = DrawArea {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h_px as i32,
            };
            draw_surface(&surface, area, palette().transparent, |dc| {
                let p = Painter::new(dc, fonts, self.scale)?;
                paint::thumb(&p, w as f32, h_px as f32);
                Ok(())
            })?;
            // SAFETY: Attaching a surface from the same device.
            unsafe { self.thumb.SetContent(&surface)? };
            self.thumb_surface = Some((surface, h_px));
        }
        let visible = vp.max_offset() > 0.0;
        let x = self.width as f32 - w as f32 - 3.0 * self.scale;
        // SAFETY: Moving a visual; hidden by pushing it off-screen when not scrollable.
        unsafe {
            self.thumb.SetOffsetX2(if visible { x } else { -1000.0 })?;
            self.thumb.SetOffsetY2((self.header_h as f32 + y).round())
        }
    }

    /// Shows the debug overlay with `lines`, or hides it when `None`.
    pub fn set_overlay(
        &mut self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        lines: Option<&[String]>,
    ) -> Result<()> {
        let Some(lines) = lines else {
            if self.overlay_surface.is_some() {
                // SAFETY: Hiding our own visual by moving it off-screen (surface is kept for reuse).
                unsafe { self.overlay.SetOffsetX2(-100_000.0)? };
            }
            return Ok(());
        };
        let (w, h) = (
            (OVERLAY_DIP.0 * self.scale) as u32,
            (OVERLAY_DIP.1 * self.scale) as u32,
        );
        if self.overlay_surface.is_none() {
            // SAFETY: New surface on the live device, attached to our visual.
            let surface = unsafe {
                gpu.dcomp.CreateSurface(
                    w,
                    h,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_ALPHA_MODE_PREMULTIPLIED,
                )
            }?;
            unsafe { self.overlay.SetContent(&surface)? };
            self.overlay_surface = Some(surface);
        }
        if let Some(surface) = &self.overlay_surface {
            let area = DrawArea {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h as i32,
            };
            draw_surface(surface, area, palette().transparent, |dc| {
                let mut p = Painter::new(dc, fonts, self.scale)?;
                paint::overlay(&mut p, w as f32, h as f32, lines);
                Ok(())
            })?;
        }
        let x = self.width as f32 - w as f32 - 16.0 * self.scale;
        // SAFETY: Positioning our own visual.
        unsafe {
            self.overlay.SetOffsetX2(x.max(0.0))?;
            self.overlay
                .SetOffsetY2(self.header_h as f32 + 12.0 * self.scale)
        }
    }
}

/// Scrollbar thumb `(height, y)` within the list track.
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
    use super::thumb_geometry;
    use luna_ui::viewport::Viewport;

    #[test]
    fn thumb_respects_minimum_and_track_bounds() {
        let mut vp = Viewport::new(28.0, 100_000, 560.0);
        let (h, y) = thumb_geometry(&vp, 32.0);
        assert_eq!(h, 32.0);
        assert_eq!(y, 0.0);
        vp.jump_to(vp.max_offset());
        let (h, y) = thumb_geometry(&vp, 32.0);
        assert!((y + h - 560.0).abs() < 0.01);
        let small = Viewport::new(28.0, 5, 560.0);
        assert_eq!(thumb_geometry(&small, 32.0).0, 560.0);
    }
}
