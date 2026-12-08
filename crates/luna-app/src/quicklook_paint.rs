//! Direct2D / DirectComposition surface renderer for Quick Preview, sharing Luna's palette,
//! fonts, rich preview painters, and dedicated DXGI composition visual for smooth video playback.

use luna_core::preview::Preview;
use luna_core::FileEntry;
use luna_render::{draw_surface, monitor_for_window, px_rect, DrawArea, GpuDevice, RectF};
use luna_ui::theme::{palette, Fonts};
use luna_ui::Painter;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVisual2};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GetClientRect, GetWindowRect, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

use crate::preview_media_ctl::MediaPlayer;
use crate::preview_pane::PaneInfo;
use crate::preview_ui_state::PreviewUiState;

pub(super) struct QlRenderer {
    pub gpu: GpuDevice,
    fonts: Fonts,
    target: IDCompositionTarget,
    root: IDCompositionVisual2,
    content: IDCompositionVisual2,
    pub video: IDCompositionVisual2,
    pub scale: f32,
}

impl QlRenderer {
    pub(super) fn new(hwnd: HWND) -> windows::core::Result<Self> {
        let gpu = GpuDevice::new_for_monitor(monitor_for_window(hwnd))?;
        let scale = dpi_scale(hwnd);
        let fonts = Fonts::new(&gpu.dwrite, scale)?;
        let dc = &gpu.dcomp;
        // SAFETY: Builds Quick Preview DirectComposition visual tree on the owning thread.
        unsafe {
            let target = dc.CreateTargetForHwnd(hwnd, true)?;
            let root = dc.CreateVisual()?;
            let content = dc.CreateVisual()?;
            let video = dc.CreateVisual()?;
            root.AddVisual(&content, false, None)?;
            root.AddVisual(&video, false, None)?;
            target.SetRoot(&root)?;
            video.SetOffsetX2(-100_000.0)?;
            dc.Commit()?;
            Ok(Self {
                gpu,
                fonts,
                target,
                root,
                content,
                video,
                scale,
            })
        }
    }

    pub(super) fn release(self) {
        // SAFETY: Detaches DComp target and commits empty tree before GPU device recreation.
        unsafe {
            let _ = self.target.SetRoot(None);
            let _ = self.root.RemoveAllVisuals();
            let dcomp = self.gpu.dcomp.clone();
            drop(self);
            let _ = dcomp.Commit();
            let _ = dcomp.WaitForCommitCompletion();
        }
    }

    pub(super) fn hide_video(&self) {
        // SAFETY: Hides dedicated video visual off-screen and commits composition state.
        unsafe {
            let _ = self.video.SetOffsetX2(-100_000.0);
            let _ = self.gpu.dcomp.Commit();
        }
    }

    pub(super) fn set_visible(&self, visible: bool) {
        let x = if visible { 0.0 } else { -100_000.0 };
        // SAFETY: Toggles root visual visibility cleanly without destroying DComp resources.
        unsafe {
            let _ = self.content.SetOffsetX2(x);
            if !visible {
                let _ = self.video.SetOffsetX2(-100_000.0);
            }
            let _ = self.gpu.dcomp.Commit();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint(
        &mut self,
        hwnd: HWND,
        status: Option<&'static str>,
        entry: Option<&FileEntry>,
        fallback: &Preview,
        ui: &mut PreviewUiState,
        player: Option<&MediaPlayer>,
        close_hot: bool,
    ) -> Option<RectF> {
        let scale = dpi_scale(hwnd);
        if (scale - self.scale).abs() > 0.01 {
            if let Ok(f) = Fonts::new(&self.gpu.dwrite, scale) {
                self.fonts = f;
                self.scale = scale;
            }
        }
        let rc = client(hwnd);
        let w = (rc.right - rc.left).max(1) as u32;
        let h = (rc.bottom - rc.top).max(1) as u32;
        // SAFETY: Creates surface matching window client size on the live DComp device.
        let Ok(surface) = (unsafe {
            self.gpu.dcomp.CreateSurface(
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )
        }) else {
            return None;
        };
        let area = DrawArea {
            left: 0,
            top: 0,
            right: w as i32,
            bottom: h as i32,
        };
        let mut video_rect = None;
        let _ = draw_surface(&surface, area, palette().surface, |dc| {
            let mut p = Painter::new(dc, &self.fonts, self.scale)?;
            if let Some(msg) = status {
                let pad = 24.0 * self.scale;
                p.text(
                    msg,
                    &self.fonts.body,
                    px_rect(pad, pad, w as f32 - pad, h as f32 - pad),
                    palette().text_muted,
                );
            } else if entry.is_some() {
                let mut info = PaneInfo {
                    entry,
                    preview: fallback,
                    is_network: false,
                    close_hot,
                    ui,
                    player,
                };
                video_rect =
                    crate::preview_pane::paint(&mut p, None, &mut info, w as f32, h as f32);
            } else if let Preview::Text(msg) = fallback {
                let pad = 24.0 * self.scale;
                p.text_raw(
                    msg,
                    &self.fonts.body,
                    px_rect(pad, pad, w as f32 - pad, h as f32 - pad),
                    palette().text,
                );
            }
            Ok(())
        });
        // SAFETY: Attaches rendered surface, places optional video visual, and commits once.
        unsafe {
            let _ = self.content.SetOffsetX2(0.0);
            let _ = self.content.SetContent(&surface);
            if let Some(vr) = video_rect {
                let _ = self.video.SetOffsetX2(vr.left.round());
                let _ = self.video.SetOffsetY2(vr.top.round());
            } else {
                let _ = self.video.SetOffsetX2(-100_000.0);
            }
            let _ = self.gpu.dcomp.Commit();
        }
        video_rect
    }
}

pub(super) fn client(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: Reading our own window's client rectangle.
    let _ = unsafe { GetClientRect(hwnd, &raw mut r) };
    r
}

pub(super) fn dpi_scale(hwnd: HWND) -> f32 {
    // SAFETY: Standard Win32 DPI query for our own HWND.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

pub(super) fn consume_wm_paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: Standard BeginPaint/EndPaint pair validating the window update region.
    unsafe {
        let _ = BeginPaint(hwnd, &raw mut ps);
        let _ = EndPaint(hwnd, &raw const ps);
    }
}

pub(super) fn create_window(main: HWND, class: PCWSTR) -> HWND {
    let mut r = RECT::default();
    // SAFETY: Reading the main window's rectangle.
    let _ = unsafe { GetWindowRect(main, &raw mut r) };
    let (mw, mh) = (r.right - r.left, r.bottom - r.top);
    let (w, h) = (mw * 3 / 4, mh * 4 / 5);
    let (x, y) = (r.left + (mw - w) / 2, r.top + (mh - h) / 2);
    let title = luna_core::path::to_wide_z(crate::i18n::ts("Quick Preview"));
    // SAFETY: Creating a top-level window owned by the main window with our class.
    let hwnd = unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            x,
            y,
            w,
            h,
            Some(main),
            None,
            Some(module.into()),
            None,
        )
    }
    .unwrap_or_default();
    if !hwnd.is_invalid() {
        luna_ui::host::set_dark_titlebar(hwnd, luna_ui::palette::is_dark());
    }
    hwnd
}
