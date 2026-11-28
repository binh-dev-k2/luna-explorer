//! DirectComposition visual tree for the main window:
//! toolbar, column header, clipped list (virtual surface scrolled by offset), thumb, notice.

use std::ops::Range;

use crate::icons::IconCache;
use crate::layout::{crumbs_x, HEADER_DIP, SUMMARY_DIP, TOOLBAR_DIP};
use crate::paint::{self, Crumb, RowStyle, ToolbarState};
use luna_core::path;
use luna_core::sort::SortKey;
use luna_core::FileEntry;
use luna_render::{draw_surface, DrawArea, GpuDevice};
use luna_ui::theme::{palette, Fonts, SCROLLBAR_DIP};
use luna_ui::viewport::{missing_ranges, thumb_geometry, Viewport};
use luna_ui::{measure, Painter};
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

/// Everything needed to paint the Home page.
pub struct HomePage<'a> {
    pub cards: &'a [crate::home::Card],
    pub sections: &'a [crate::home::Section],
    pub hover: Option<usize>,
    pub greeting: &'a str,
}
const NOTICE_DIP: f32 = 60.0;

pub struct Scene {
    _target: IDCompositionTarget,
    _root: IDCompositionVisual2,
    list_clip: IDCompositionVisual2,
    list_content: IDCompositionVisual2,
    list_surface: IDCompositionVirtualSurface,
    toolbar: IDCompositionVisual2,
    header: IDCompositionVisual2,
    thumb: IDCompositionVisual2,
    thumb_h: u32,
    notice: IDCompositionVisual2,
    sidebar: IDCompositionVisual2,
    home: IDCompositionVisual2,
    status: IDCompositionVisual2,
    pub sidebar_w: u32,
    valid: Range<usize>,
    pub crumbs: Vec<(f32, f32)>,
    crumb_paths: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

fn new_surface(gpu: &GpuDevice, w: u32, h: u32) -> Result<IDCompositionSurface> {
    // SAFETY: Creating a surface on the live device.
    unsafe {
        gpu.dcomp.CreateSurface(
            w.max(1),
            h.max(1),
            DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_ALPHA_MODE_PREMULTIPLIED,
        )
    }
}

fn full(w: u32, h: u32) -> DrawArea {
    DrawArea {
        left: 0,
        top: 0,
        right: w as i32,
        bottom: h as i32,
    }
}

impl Scene {
    pub fn new(gpu: &GpuDevice, hwnd: HWND) -> Result<Self> {
        let dc = &gpu.dcomp;
        // SAFETY: Object creation and tree building on one live device for our own window.
        unsafe {
            let target = dc.CreateTargetForHwnd(hwnd, true)?;
            let root = dc.CreateVisual()?;
            let v: [IDCompositionVisual2; 9] = [
                dc.CreateVisual()?,
                dc.CreateVisual()?,
                dc.CreateVisual()?,
                dc.CreateVisual()?,
                dc.CreateVisual()?,
                dc.CreateVisual()?,
                dc.CreateVisual()?,
                dc.CreateVisual()?,
                dc.CreateVisual()?,
            ];
            let list_surface = dc.CreateVirtualSurface(
                1,
                1,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?;
            let [list_clip, list_content, toolbar, header, thumb, notice, sidebar, home, status] =
                v;
            list_content.SetContent(&list_surface)?;
            list_clip.AddVisual(&list_content, true, None::<&IDCompositionVisual>)?;
            for child in [
                &list_clip, &home, &header, &sidebar, &toolbar, &thumb, &notice, &status,
            ] {
                // insertAbove = false with no reference puts each child on top of the
                // previous ones, so this list is bottom-to-top z-order.
                root.AddVisual(child, false, None::<&IDCompositionVisual>)?;
            }
            target.SetRoot(&root)?;
            Ok(Self {
                _target: target,
                _root: root,
                list_clip,
                list_content,
                list_surface,
                toolbar,
                header,
                thumb,
                thumb_h: 0,
                notice,
                sidebar,
                sidebar_w: 0,
                home,
                status,
                valid: 0..0,
                crumbs: Vec::new(),
                crumb_paths: Vec::new(),
                width: 1,
                height: 1,
                scale: 1.0,
            })
        }
    }

    pub fn toolbar_h(&self) -> u32 {
        (TOOLBAR_DIP * self.scale).round() as u32
    }

    pub fn header_h(&self) -> u32 {
        ((HEADER_DIP + SUMMARY_DIP) * self.scale).round() as u32
    }

    /// Top of the list area.
    pub fn list_top(&self) -> u32 {
        self.toolbar_h() + self.header_h()
    }

    pub fn status_h(&self) -> u32 {
        (crate::layout::STATUS_DIP * self.scale).round() as u32
    }

    pub fn list_height(&self) -> f32 {
        self.height
            .saturating_sub(self.list_top() + self.status_h()) as f32
    }

    /// Width of the list/header area to the right of the sidebar.
    pub fn list_w(&self) -> u32 {
        self.width.saturating_sub(self.sidebar_w).max(1)
    }

    pub fn crumb_path(&self, i: usize) -> Option<&str> {
        self.crumb_paths.get(i).map(String::as_str)
    }

    /// Forces the scrollbar thumb to be redrawn (new theme colours).
    pub fn force_thumb_repaint(&mut self) {
        self.thumb_h = 0;
    }

    pub fn layout(&mut self, width: u32, height: u32, scale: f32) -> Result<()> {
        self.width = width.max(1);
        self.height = height.max(1);
        self.scale = scale;
        self.sidebar_w = crate::sidebar::width_for(self.width as f32, scale) as u32;
        let clip = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: self.list_w() as f32,
            bottom: self.list_height(),
        };
        // SAFETY: Positioning our own visuals.
        unsafe {
            let x = self.sidebar_w as f32;
            self.header.SetOffsetX2(x)?;
            self.header.SetOffsetY2(self.toolbar_h() as f32)?;
            self.list_clip.SetOffsetX2(x)?;
            self.list_clip.SetOffsetY2(self.list_top() as f32)?;
            self.sidebar
                .SetOffsetX2(if self.sidebar_w == 0 { -100_000.0 } else { 0.0 })?;
            self.sidebar.SetOffsetY2(self.toolbar_h() as f32)?;
            self.list_clip.SetClip2(&raw const clip)?;
        }
        self.thumb_h = 0;
        Ok(())
    }

    /// Discards painted rows and resizes the list surface (new folder, batch, sort, width).
    pub fn invalidate_list(&mut self, content_h: f32) -> Result<()> {
        self.valid = 0..0;
        // SAFETY: Resizing our own virtual surface.
        unsafe {
            self.list_surface
                .Resize(self.list_w(), (content_h.ceil() as u32).max(1))
        }
    }

    pub fn paint_toolbar(
        &mut self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        current: &str,
        enabled: [bool; 4],
        status: &str,
        hot: paint::Hot,
    ) -> Result<()> {
        let (crumbs, truncated) = self.layout_crumbs(gpu, fonts, current)?;
        self.crumbs = crumbs.iter().map(|c| (c.x0, c.x1)).collect();
        let (w, h) = (self.width, self.toolbar_h());
        let surface = new_surface(gpu, w, h)?;
        let st = ToolbarState {
            hot,
            enabled,
            crumbs: &crumbs,
            truncated,
            status,
        };
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint::toolbar(&mut p, w as f32, h as f32, &st);
            Ok(())
        })?;
        // SAFETY: Attaching a surface from the same device.
        unsafe { self.toolbar.SetContent(&surface) }
    }

    /// Positions breadcrumb segments, dropping leading ones that do not fit.
    fn layout_crumbs(
        &mut self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        current: &str,
    ) -> Result<(Vec<Crumb>, bool)> {
        let s = self.scale;
        let segs = if current == crate::home::HOME {
            vec![("Home".to_owned(), current.to_owned())]
        } else {
            path::segments(current)
        };
        let widths: Vec<f32> = segs
            .iter()
            .map(|(l, _)| measure(&gpu.dwrite, &fonts.title, l))
            .collect::<Result<_>>()?;
        let gap = 22.0 * s;
        let avail = self.width as f32 - 220.0 * s - crumbs_x(s) - 24.0 * s;
        let mut first = 0;
        while first + 1 < segs.len()
            && widths[first..].iter().sum::<f32>() + gap * (segs.len() - first) as f32 > avail
        {
            first += 1;
        }
        let truncated = first > 0;
        let mut x = crumbs_x(s) + if truncated { 22.0 * s } else { 0.0 };
        let mut out = Vec::new();
        self.crumb_paths.clear();
        for ((label, full_path), w) in segs.into_iter().zip(widths).skip(first) {
            out.push(Crumb {
                label,
                x0: x,
                x1: x + w,
            });
            self.crumb_paths.push(full_path);
            x += w + gap;
        }
        Ok((out, truncated))
    }

    pub fn paint_sidebar(
        &self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        items: &[crate::sidebar::Item],
        current: &str,
        hover: Option<usize>,
    ) -> Result<()> {
        if self.sidebar_w == 0 {
            return Ok(());
        }
        let (w, h) = (self.sidebar_w, self.height.saturating_sub(self.toolbar_h()));
        let surface = new_surface(gpu, w, h)?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            crate::sidebar::paint(&mut p, items, w as f32, h as f32, current, hover);
            Ok(())
        })?;
        // SAFETY: Attaching a surface from the same device.
        unsafe { self.sidebar.SetContent(&surface) }
    }

    pub fn paint_header(
        &self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        sort: SortKey,
        descending: bool,
        summary: &paint::Summary,
        hot: Option<SortKey>,
    ) -> Result<()> {
        let (w, h) = (self.list_w(), self.header_h());
        let surface = new_surface(gpu, w, h)?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint::header(&mut p, w as f32, h as f32, sort, descending, summary, hot);
            Ok(())
        })?;
        // SAFETY: Attaching a surface from the same device.
        unsafe { self.header.SetContent(&surface) }
    }

    /// Paints newly needed rows, trims the rest and scrolls by offset. Returns rows painted.
    pub fn sync_list(
        &mut self,
        fonts: &Fonts,
        icons: &IconCache,
        entries: &[FileEntry],
        vp: &Viewport,
        style: &RowStyle,
    ) -> Result<usize> {
        let want = vp.wanted_rows(8);
        let mut painted = 0;
        for range in missing_ranges(&self.valid, &want) {
            painted += range.len();
            self.paint_rows(fonts, icons, entries, range, style)?;
        }
        if self.valid != want {
            self.valid = want.clone();
            if !want.is_empty() {
                let keep = self.rows_rect(vp.row_h, &want);
                // SAFETY: Trimming our own surface to the retained rows.
                unsafe { self.list_surface.Trim(Some(&[keep]))? };
            }
        }
        // SAFETY: Integer offsets keep text crisp.
        unsafe { self.list_content.SetOffsetY2(-vp.offset.round())? };
        Ok(painted)
    }

    pub fn repaint_rows(
        &mut self,
        fonts: &Fonts,
        icons: &IconCache,
        entries: &[FileEntry],
        rows: &[usize],
        style: &RowStyle,
    ) -> Result<()> {
        let mut grid_rows: Vec<usize> = rows.iter().map(|&i| style.row_of(i)).collect();
        grid_rows.dedup();
        for row in grid_rows.into_iter().filter(|r| self.valid.contains(r)) {
            self.paint_rows(fonts, icons, entries, row..row + 1, style)?;
        }
        Ok(())
    }

    /// Repaints every materialized row in one update (bulk selection changes).
    pub fn repaint_visible(
        &mut self,
        fonts: &Fonts,
        icons: &IconCache,
        entries: &[FileEntry],
        style: &RowStyle,
    ) -> Result<()> {
        if self.valid.is_empty() {
            return Ok(());
        }
        self.paint_rows(fonts, icons, entries, self.valid.clone(), style)
    }

    fn rows_rect(&self, row_h: f32, range: &Range<usize>) -> RECT {
        RECT {
            left: 0,
            top: (range.start as f32 * row_h).round() as i32,
            right: self.list_w() as i32,
            bottom: (range.end as f32 * row_h).round() as i32,
        }
    }

    fn paint_rows(
        &self,
        fonts: &Fonts,
        icons: &IconCache,
        entries: &[FileEntry],
        range: Range<usize>,
        style: &RowStyle,
    ) -> Result<()> {
        let r = self.rows_rect(style.row_h, &range);
        let area = DrawArea {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        };
        draw_surface(&self.list_surface, area, palette().base, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint::rows(&mut p, icons, entries, range, style);
            Ok(())
        })
    }

    pub fn sync_thumb(&mut self, gpu: &GpuDevice, fonts: &Fonts, vp: &Viewport) -> Result<()> {
        let (h, y) = thumb_geometry(vp, MIN_THUMB_DIP * self.scale);
        let w = (SCROLLBAR_DIP * self.scale).round().max(2.0) as u32;
        let h_px = h.round().max(1.0) as u32;
        if self.thumb_h != h_px {
            let surface = new_surface(gpu, w, h_px)?;
            draw_surface(&surface, full(w, h_px), palette().transparent, |dc| {
                let p = Painter::new(dc, fonts, self.scale)?;
                let r = luna_render::px_rect(0.0, 0.0, w as f32, h_px as f32);
                p.fill_round(r, w as f32 / 2.0, palette().thumb);
                Ok(())
            })?;
            // SAFETY: Attaching a surface from the same device.
            unsafe { self.thumb.SetContent(&surface)? };
            self.thumb_h = h_px;
        }
        let x = if vp.max_offset() > 0.0 {
            self.width as f32 - w as f32 - 3.0 * self.scale
        } else {
            -1000.0
        };
        // SAFETY: Moving our own visual.
        unsafe {
            self.thumb.SetOffsetX2(x)?;
            self.thumb.SetOffsetY2((self.list_top() as f32 + y).round())
        }
    }

    /// Shows a centered message over the list area (loading, empty, error) or hides it.
    /// Paints the Home page into its own visual covering the content area.
    pub fn paint_home(
        &self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        icons: &IconCache,
        page: &HomePage,
    ) -> Result<()> {
        let (w, h) = (self.list_w(), self.height.saturating_sub(self.toolbar_h()));
        let surface = new_surface(gpu, w, h)?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            let header = crate::home::Header {
                greeting: page.greeting,
            };
            crate::home::paint(
                &mut p,
                icons,
                page.cards,
                page.sections,
                (w as f32, h as f32),
                page.hover,
                &header,
            );
            Ok(())
        })?;
        // SAFETY: Attaching a surface from the same device to our own visual.
        unsafe { self.home.SetContent(&surface) }
    }

    /// Switches between the Home page and the folder view by moving visuals on/off screen.
    pub fn set_home_mode(&self, on: bool) -> Result<()> {
        const OFF: f32 = -100_000.0;
        let x = self.sidebar_w as f32;
        // SAFETY: Positioning our own visuals.
        unsafe {
            self.home.SetOffsetX2(if on { x } else { OFF })?;
            self.home.SetOffsetY2(self.toolbar_h() as f32)?;
            self.header.SetOffsetX2(if on { OFF } else { x })?;
            self.list_clip.SetOffsetX2(if on { OFF } else { x })
        }
    }

    /// Paints the status bar under the content area.
    pub fn paint_status(
        &self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        text: &str,
        view: crate::layout::View,
        hot: Option<crate::layout::View>,
    ) -> Result<()> {
        let (w, h) = (self.list_w(), self.status_h());
        let surface = new_surface(gpu, w, h)?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint::status(&mut p, w as f32, h as f32, text, view, hot);
            Ok(())
        })?;
        // SAFETY: Attaching and positioning our own visual.
        unsafe {
            self.status.SetContent(&surface)?;
            self.status.SetOffsetX2(self.sidebar_w as f32)?;
            self.status
                .SetOffsetY2(self.height.saturating_sub(h) as f32)
        }
    }

    pub fn set_notice(&self, gpu: &GpuDevice, fonts: &Fonts, text: Option<&str>) -> Result<()> {
        let Some(text) = text else {
            // SAFETY: Hiding our own visual off-screen.
            return unsafe { self.notice.SetOffsetX2(-100_000.0) };
        };
        let s = self.scale;
        let (w, h) = (self.list_w(), (NOTICE_DIP * s) as u32);
        let surface = new_surface(gpu, w, h)?;
        let tw = measure(&gpu.dwrite, &fonts.title, text)?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, s)?;
            let x = ((w as f32 - tw) / 2.0).max(16.0 * s);
            paint::notice(&mut p, x, w as f32, h as f32, text);
            Ok(())
        })?;
        // SAFETY: Attaching and positioning our own visual.
        unsafe {
            self.notice.SetContent(&surface)?;
            self.notice.SetOffsetX2(self.sidebar_w as f32)?;
            self.notice.SetOffsetY2(self.list_top() as f32 + 40.0 * s)
        }
    }
}
