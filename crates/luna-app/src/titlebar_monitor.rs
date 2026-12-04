//! Monitor work-area lookup and auto-hide taskbar clamping for maximized borderless windows.

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA,
};

/// Small edge inset (px) so an auto-hide taskbar can still reveal when maximized.
const AUTOHIDE_INSET_PX: i32 = 2;

/// Adjusts a maximized monitor work rect so it never covers or blocks an auto-hide taskbar.
pub(crate) fn clamp_maximized_rect(mut work: RECT, monitor: RECT, auto_hide: [bool; 4]) -> RECT {
    if auto_hide[0] && work.left == monitor.left {
        work.left += AUTOHIDE_INSET_PX;
    }
    if auto_hide[1] && work.top == monitor.top {
        work.top += AUTOHIDE_INSET_PX;
    }
    if auto_hide[2] && work.right == monitor.right {
        work.right -= AUTOHIDE_INSET_PX;
    }
    if auto_hide[3] && work.bottom == monitor.bottom {
        work.bottom -= AUTOHIDE_INSET_PX;
    }
    work
}

fn has_auto_hide_taskbar(monitor: RECT, edge: u32) -> bool {
    let mut abd = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: HWND::default(),
        uCallbackMessage: 0,
        uEdge: edge,
        rc: monitor,
        lParam: LPARAM(0),
    };
    // SAFETY: Query-only `SHAppBarMessage` call with initialized `APPBARDATA`.
    unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &raw mut abd) != 0 }
}

pub(super) fn monitor_work_and_autohide(hwnd: HWND) -> Option<(RECT, RECT, [bool; 4])> {
    // SAFETY: Queries the monitor nearest to our own window.
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `mi.cbSize` is initialized and points to our stack struct.
    if !unsafe { GetMonitorInfoW(hmon, &raw mut mi) }.as_bool() {
        return None;
    }
    let m = mi.rcMonitor;
    let ah = [
        has_auto_hide_taskbar(m, ABE_LEFT),
        has_auto_hide_taskbar(m, ABE_TOP),
        has_auto_hide_taskbar(m, ABE_RIGHT),
        has_auto_hide_taskbar(m, ABE_BOTTOM),
    ];
    Some((mi.rcWork, m, ah))
}
