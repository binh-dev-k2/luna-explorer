//! GDI painting for Quick Preview when no Windows preview handler owns the window.

use luna_core::preview::Preview;
use windows::core::w;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    SelectObject, SetBkMode, SetStretchBltMode, SetTextColor, StretchDIBits, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DT_EXPANDTABS, DT_NOPREFIX, DT_WORDBREAK, HALFTONE,
    HDC, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GetClientRect, GetWindowRect, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

pub(super) fn client(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: Reading our own window's client rectangle.
    let _ = unsafe { GetClientRect(hwnd, &raw mut r) };
    r
}

fn colors() -> (COLORREF, COLORREF) {
    if luna_ui::palette::is_dark() {
        (COLORREF(0x0020_2020), COLORREF(0x00E6_E6E6))
    } else {
        (COLORREF(0x00FA_FAFA), COLORREF(0x0020_2020))
    }
}

/// Draws text in our fallback font inside `rc` padded by `pad`.
///
/// # Safety
/// `dc` must be a valid active paint DC for `hwnd`.
unsafe fn draw_text(dc: HDC, rc: RECT, pad: i32, scale: f32, fg: COLORREF, text: &str) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let dip = match crate::display::opts().preview_text_size {
        crate::display::TextSize::Small => 12.0,
        crate::display::TextSize::Medium => 14.0,
        crate::display::TextSize::Large => 17.0,
    };
    // SAFETY: Valid font creation, selection, text draw, and cleanup on `dc`.
    unsafe {
        let font = CreateFontW(
            -((dip * scale) as i32),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            0,
            w!("Cascadia Mono"),
        );
        let old = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, fg);
        let mut area = RECT {
            left: pad,
            top: pad,
            right: rc.right - pad,
            bottom: rc.bottom - pad,
        };
        DrawTextW(
            dc,
            &mut wide,
            &raw mut area,
            DT_NOPREFIX | DT_EXPANDTABS | DT_WORDBREAK,
        );
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
    }
}

/// Draws fallback content (`Opening…`, `Loading…`, decoded image, text, or unsupported message).
pub(super) fn paint(hwnd: HWND, status: Option<&'static str>, fallback: Option<&Preview>) {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: Standard BeginPaint/EndPaint pair on our own window; GDI objects created here
    // are selected out and deleted before returning.
    unsafe {
        let dc = BeginPaint(hwnd, &raw mut ps);
        let rc = client(hwnd);
        let (bg, fg) = colors();
        let brush = CreateSolidBrush(bg);
        FillRect(dc, &raw const rc, brush);
        let _ = DeleteObject(brush.into());
        let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
        let pad = (24.0 * scale) as i32;
        if let Some(msg) = status {
            draw_text(dc, rc, pad, scale, fg, crate::i18n::ts(msg));
        } else if let Some(fb) = fallback {
            match fb {
                Preview::Image {
                    width,
                    height,
                    pixels,
                } => {
                    let (aw, ah) = ((rc.right - 2 * pad).max(1), (rc.bottom - 2 * pad).max(1));
                    let k = (aw as f32 / *width as f32)
                        .min(ah as f32 / *height as f32)
                        .min(scale.max(1.0));
                    let (dw, dh) = ((*width as f32 * k) as i32, (*height as f32 * k) as i32);
                    let (dx, dy) = ((rc.right - dw) / 2, (rc.bottom - dh) / 2);
                    let info = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: *width as i32,
                            biHeight: -(*height as i32),
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    SetStretchBltMode(dc, HALFTONE);
                    StretchDIBits(
                        dc,
                        dx,
                        dy,
                        dw,
                        dh,
                        0,
                        0,
                        *width as i32,
                        *height as i32,
                        Some(pixels.as_ptr().cast()),
                        &raw const info,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                }
                other => {
                    let text = match other {
                        Preview::Text(t) => t.as_str(),
                        _ => crate::i18n::ts("No preview for this file"),
                    };
                    draw_text(dc, rc, pad, scale, fg, text);
                }
            }
        }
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
