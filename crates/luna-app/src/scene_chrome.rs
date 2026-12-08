//! Scene surfaces for chrome: toolbar, sidebar, Home page, status bar and notices.

use super::*;

/// Paints an overlay or popup surface `(painter, width, height)`.
pub type PaintFn<'a> = &'a dyn Fn(&mut Painter, f32, f32);

impl Scene {
    // One call per toolbar repaint; grouping these into a struct would only move the list.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_toolbar(
        &mut self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        current: &str,
        enabled: [bool; 4],
        search: (
            &str,
            bool,
            &crate::textfield::FieldView,
            luna_core::search_query::SearchScope,
            bool,
        ),
        hot: paint::Hot,
        address: Option<&crate::textfield::FieldView>,
        tag_label: Option<&str>,
        mtp_devices: &[luna_core::wpd_path::MtpDevice],
    ) -> Result<()> {
        let (crumbs, truncated) =
            self.layout_crumbs(gpu, fonts, current, tag_label, mtp_devices)?;
        self.crumbs = crumbs.iter().map(|c| (c.x0, c.x1)).collect();
        let (w, h) = (self.width, self.toolbar_row_h());
        let surface = new_surface(gpu, w, h)?;
        let st = ToolbarState {
            hot,
            enabled,
            crumbs: &crumbs,
            truncated,
            search: paint::SearchBox {
                query: search.0,
                active: search.1,
                view: search.2,
                scope: search.3,
                has_error: search.4,
            },
            address,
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
        tag_label: Option<&str>,
        mtp_devices: &[luna_core::wpd_path::MtpDevice],
    ) -> Result<(Vec<Crumb>, bool)> {
        let s = self.scale;
        let mut segs = if current == crate::home::HOME {
            vec![("Home".to_owned(), current.to_owned())]
        } else if current == crate::recycle::RECYCLE_BIN {
            vec![("Recycle Bin".to_owned(), current.to_owned())]
        } else if current.eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL) {
            vec![("Network".to_owned(), current.to_owned())]
        } else if luna_core::shell_ns::is_wsl_root(current) {
            vec![("Linux".to_owned(), current.to_owned())]
        } else if current.starts_with(luna_core::tags::TAG_PREFIX) {
            let label = tag_label.map_or_else(
                || current.to_owned(),
                |name| format!("{}: {name}", crate::i18n::ts("Tags")),
            );
            vec![(label, current.to_owned())]
        } else if let Some(mtp_segs) = luna_core::wpd_path::display_crumbs(current, mtp_devices) {
            mtp_segs
        } else {
            path::segments(current)
        };
        if let Some((label, _)) = segs.first_mut() {
            if luna_core::shell_ns::is_wsl_root(label) {
                "Linux".clone_into(label);
            }
        }
        let widths: Vec<f32> = segs
            .iter()
            .map(|(l, _)| measure(&gpu.dwrite, &fonts.title, &crate::i18n::tr_owned(l)))
            .collect::<Result<_>>()?;
        let gap = 22.0 * s;
        let avail = crate::layout::search_box_x(self.width as f32, s).0 - crumbs_x(s) - 34.0 * s;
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
        hover: Option<crate::sidebar::SideHit>,
        ind_y: Option<f32>,
    ) -> Result<()> {
        if self.sidebar_w == 0 {
            return Ok(());
        }
        let (w, h) = (self.sidebar_w, self.side_height());
        let surface = new_surface(gpu, w, h)?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            crate::sidebar::paint(
                &mut p,
                items,
                w as f32,
                h as f32,
                current,
                hover,
                self.sidebar_collapsed,
                ind_y,
            );
            Ok(())
        })?;
        // SAFETY: Attaching a surface from the same device.
        unsafe { self.sidebar.SetContent(&surface) }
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
        let (w, h) = (
            self.list_w(),
            self.status_y().saturating_sub(self.content_top()),
        );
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
        let x = self.list_x() as f32;
        // SAFETY: Positioning our own visuals.
        unsafe {
            self.home.SetOffsetX2(if on { x } else { OFF })?;
            self.home.SetOffsetY2(self.content_top() as f32)?;
            self.pane.header.SetOffsetX2(if on { OFF } else { x })?;
            self.pane.clip.SetOffsetX2(if on { OFF } else { x })
        }
    }

    /// Paints the status bar under the content area.
    pub fn paint_status(
        &self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        bar: &paint::StatusBar,
    ) -> Result<()> {
        // The status bar spans both panes in split view.
        let (w, h) = (self.content_w(), self.status_h());
        let surface = new_surface(gpu, w, h)?;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            paint::status(&mut p, w as f32, h as f32, bar);
            Ok(())
        })?;
        // SAFETY: Attaching and positioning our own visual.
        unsafe {
            self.status.SetContent(&surface)?;
            self.status.SetOffsetX2(self.sidebar_w as f32)?;
            self.status.SetOffsetY2(self.status_y() as f32)
        }
    }

    pub fn set_notice(&self, gpu: &GpuDevice, fonts: &Fonts, text: Option<&str>) -> Result<()> {
        let Some(text) = text else {
            // SAFETY: Hiding our own visual off-screen.
            return unsafe { self.pane.notice.SetOffsetX2(-100_000.0) };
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
            self.pane.notice.SetContent(&surface)?;
            self.pane.notice.SetOffsetX2(self.list_x() as f32)?;
            self.pane
                .notice
                .SetOffsetY2(self.list_top() as f32 + 40.0 * s)
        }
    }

    pub fn preview_video_visual(&self) -> &IDCompositionVisual2 {
        &self.preview_video
    }

    pub fn hide_preview_video(&self) -> Result<()> {
        // SAFETY: Moves video overlay visual off-screen when not playing video.
        unsafe { self.preview_video.SetOffsetX2(-100_000.0) }
    }

    /// Paints the preview pane at the right edge of the window; returns video box in surface coords.
    pub fn paint_preview(
        &self,
        gpu: &GpuDevice,
        fonts: &Fonts,
        icons: &IconCache,
        info: &mut crate::preview_pane::PaneInfo,
    ) -> Result<Option<luna_render::RectF>> {
        if self.preview_w == 0 {
            let _ = self.hide_preview_video();
            return Ok(None);
        }
        let (w, h) = (self.preview_w, self.side_height());
        let surface = new_surface(gpu, w, h)?;
        let mut video_rect = None;
        draw_surface(&surface, full(w, h), palette().transparent, |dc| {
            let mut p = Painter::new(dc, fonts, self.scale)?;
            video_rect = crate::preview_pane::paint(&mut p, Some(icons), info, w as f32, h as f32);
            Ok(())
        })?;
        // SAFETY: Attaching a surface from the same device and positioning optional video overlay.
        unsafe {
            self.preview.SetContent(&surface)?;
            if let Some(vr) = video_rect {
                let vx = (self.width - self.preview_w) as f32 + vr.left;
                let vy = self.content_top() as f32 + vr.top;
                self.preview_video.SetOffsetX2(vx.round())?;
                self.preview_video.SetOffsetY2(vy.round())?;
            } else {
                self.preview_video.SetOffsetX2(-100_000.0)?;
            }
        }
        Ok(video_rect)
    }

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
