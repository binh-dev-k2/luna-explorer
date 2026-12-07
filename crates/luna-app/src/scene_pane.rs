//! One list pane's visuals. Split view keeps two; the focused one is `Scene::pane`.

use super::*;
use windows::Win32::Graphics::DirectComposition::IDCompositionDesktopDevice;

pub(super) struct ListPane {
    pub clip: IDCompositionVisual2,
    pub content: IDCompositionVisual2,
    pub surface: IDCompositionVirtualSurface,
    pub header: IDCompositionVisual2,
    pub thumb: IDCompositionVisual2,
    pub thumb_h: u32,
    pub notice: IDCompositionVisual2,
    pub valid: Range<usize>,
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
                notice: dc.CreateVisual()?,
                valid: 0..0,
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

    /// `(x, width)` of pane side 0 (left) or 1 (right).
    pub fn side_rect(&self, side: usize) -> (u32, u32) {
        let (x, w) = (self.sidebar_w, self.content_w());
        if !self.split {
            return (x, w);
        }
        let divider = (2.0 * self.scale).round().max(1.0) as u32;
        let left = (w.saturating_sub(divider)) / 2;
        if side == 0 {
            (x, left.max(1))
        } else {
            (x + left + divider, w.saturating_sub(left + divider).max(1))
        }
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
        std::mem::swap(&mut self.pane, &mut self.other);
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
        // SAFETY: Moving our own visual.
        unsafe {
            self.pane.thumb.SetOffsetX2(x)?;
            self.pane
                .thumb
                .SetOffsetY2((self.list_top() as f32 + y).round())
        }
    }
}
