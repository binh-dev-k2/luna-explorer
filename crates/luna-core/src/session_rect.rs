//! Monitor work-area clamping and Win32 window placement reading for `session.rs`.

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, SW_SHOWMAXIMIZED, WINDOWPLACEMENT,
};

use super::WindowRect;

/// Clamps `rect` onto the best-matching monitor work area (`(left, top, right, bottom)`).
pub fn clamp_rect(
    rect: WindowRect,
    monitors: &[(i32, i32, i32, i32)],
    min_w: i32,
    min_h: i32,
) -> WindowRect {
    let Some(&best) = monitors.iter().max_by_key(|&&(l, t, r, b)| {
        let ox = (rect.x + rect.w).min(r) - rect.x.max(l);
        let oy = (rect.y + rect.h).min(b) - rect.y.max(t);
        if ox > 0 && oy > 0 {
            i64::from(ox) * i64::from(oy)
        } else {
            let rcx = i64::from(rect.x) + i64::from(rect.w) / 2;
            let rcy = i64::from(rect.y) + i64::from(rect.h) / 2;
            let mcx = i64::from(l) + i64::from(r - l) / 2;
            let mcy = i64::from(t) + i64::from(b - t) / 2;
            -((rcx - mcx).abs() + (rcy - mcy).abs())
        }
    }) else {
        return WindowRect {
            w: rect.w.max(min_w),
            h: rect.h.max(min_h),
            ..rect
        };
    };
    let (ml, mt, mr, mb) = best;
    let mw = (mr - ml).max(1);
    let mh = (mb - mt).max(1);
    let w = rect.w.clamp(min_w.min(mw), mw);
    let h = rect.h.clamp(min_h.min(mh), mh);
    let x = rect.x.clamp(ml, (mr - w).max(ml));
    let y = rect.y.clamp(mt, (mb - h).max(mt));
    WindowRect {
        x,
        y,
        w,
        h,
        maximized: rect.maximized,
    }
}

/// Work areas `(left, top, right, bottom)` for all attached monitors.
pub fn monitor_work_areas() -> Vec<(i32, i32, i32, i32)> {
    unsafe extern "system" fn cb(hm: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        let out = &mut *(lp.0 as *mut Vec<(i32, i32, i32, i32)>);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hm, &raw mut info).as_bool() {
            let r = info.rcWork;
            out.push((r.left, r.top, r.right, r.bottom));
        }
        BOOL(1)
    }
    let mut areas = Vec::new();
    // SAFETY: Stack `Vec` pointer stays valid for the synchronous `EnumDisplayMonitors` callback.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(cb), LPARAM(&raw mut areas as isize)) };
    areas
}

/// Reads the normal (restored) window rect and maximized flag via `GetWindowPlacement`.
pub fn read_window_rect(hwnd: HWND) -> Option<WindowRect> {
    let mut wp = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: `wp` is properly sized for `GetWindowPlacement` on our window handle.
    unsafe { GetWindowPlacement(hwnd, &raw mut wp) }.ok()?;
    let r = wp.rcNormalPosition;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    (w > 0 && h > 0).then_some(WindowRect {
        x: r.left,
        y: r.top,
        w,
        h,
        maximized: wp.showCmd == SW_SHOWMAXIMIZED.0 as u32,
    })
}
