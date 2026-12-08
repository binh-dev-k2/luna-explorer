//! Scene chrome painting helpers for tabs, popups, overlays, and column headers.

use super::PaintFn;
use crate::paint;
use crate::scene::{draw_surface, full, new_surface, Scene};
use luna_core::sort::SortKey;
use luna_render::GpuDevice;
use luna_ui::theme::{palette, Fonts};
use luna_ui::Painter;
use windows::core::Result;

impl Scene {
    /// Paints the tab strip at the top of the window.
    pub fn paint_tabs(
        &self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        view: &crate::tabstrip::TabsView,
    ) -> Result<()> {
        let (w, h) = (self.width, self.tabs_h());
        let surface = new_surface(gpu, w, h)?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            crate::tabstrip::paint(&mut p, w as f32, h as f32, view);
            Ok(())
        })?;
        // SAFETY: Attaching a surface from the same device to our own visual.
        unsafe { self.tabs.SetContent(&surface) }
    }

    /// Shows the floating Tasks panel at `(x, y)` sized `w` x `h`, or hides it (`None`).
    pub fn paint_tasks(
        &self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        at: Option<(f32, f32, u32, u32)>,
        paint: &dyn Fn(&mut Painter, f32, f32),
    ) -> Result<()> {
        let Some((x, y, w, h)) = at else {
            // SAFETY: Hiding our own visual off-screen.
            return unsafe { self.tasks.SetOffsetX2(-100_000.0) };
        };
        let surface = new_surface(gpu, w.max(1), h.max(1))?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint(&mut p, w as f32, h as f32);
            Ok(())
        })?;
        // SAFETY: Attaching and placing our own visual.
        unsafe {
            self.tasks.SetContent(&surface)?;
            self.tasks.SetOffsetX2(x.round())?;
            self.tasks.SetOffsetY2(y.round())
        }
    }

    /// Shows a popup at `(x, y)` sized `w` x `h` painted by `paint`, or hides it (`None`).
    pub fn paint_popup(
        &self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        at: Option<(f32, f32, u32, u32)>,
        paint: &dyn Fn(&mut Painter, f32, f32),
    ) -> Result<()> {
        let Some((x, y, w, h)) = at else {
            // SAFETY: Hiding our own visual off-screen.
            return unsafe { self.popup.SetOffsetX2(-100_000.0) };
        };
        let surface = new_surface(gpu, w.max(1), h.max(1))?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint(&mut p, w as f32, h as f32);
            Ok(())
        })?;
        // SAFETY: Attaching and placing our own visual.
        unsafe {
            self.popup.SetContent(&surface)?;
            self.popup.SetOffsetX2(x.round())?;
            self.popup.SetOffsetY2(y.round())
        }
    }

    /// Paints a full-window overlay (shortcuts, settings) with `paint`, or hides it (`None`).
    pub fn paint_overlay(
        &self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        paint: Option<PaintFn>,
    ) -> Result<()> {
        let Some(paint) = paint else {
            // SAFETY: Hiding our own visual off-screen.
            return unsafe { self.overlay.SetOffsetX2(-100_000.0) };
        };
        let (w, h) = (self.width, self.height);
        let surface = new_surface(gpu, w, h)?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint(&mut p, w as f32, h as f32);
            Ok(())
        })?;
        // SAFETY: Attaching and showing our own visual.
        unsafe {
            self.overlay.SetContent(&surface)?;
            self.overlay.SetOffsetX2(0.0)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint_header(
        &self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        sort: SortKey,
        descending: bool,
        summary: &paint::Summary,
        actionbar: &crate::actionbar::ActionBarState,
        hot: Option<SortKey>,
    ) -> Result<()> {
        let (w, h) = (self.list_w(), self.header_h());
        let surface = new_surface(gpu, w, h)?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint::header(
                &mut p, w as f32, h as f32, sort, descending, summary, actionbar, hot,
            );
            Ok(())
        })?;
        // SAFETY: Attaching a surface from the same device.
        unsafe { self.pane.header.SetContent(&surface) }
    }
}
