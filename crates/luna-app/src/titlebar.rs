//! Borderless custom title bar: `WM_NCCALCSIZE`, `WM_NCHITTEST` (with Win11 Snap Layouts via
//! `HTMAXBUTTON`), non-client hover/press tracking, and maximize/auto-hide taskbar clamping.

use super::*;
use crate::tabstrip::{caption_hit, hit, layout, CaptionButton};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, IsZoomed, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTCLOSE,
    HTLEFT, HTMAXBUTTON, HTMINBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, NCCALCSIZE_PARAMS,
    SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, WM_ACTIVATE, WM_CLOSE, WM_NCACTIVATE, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCMOUSEMOVE, WM_NCPAINT, WM_SYSCOMMAND,
};

/// `WM_NCMOUSELEAVE` (winuser.h), not exported by the `windows` crate.
const WM_NCMOUSELEAVE: u32 = 0x02A2;
/// Small top-edge inset (px) so an auto-hide taskbar can still reveal when maximized.
const AUTOHIDE_INSET_PX: i32 = 2;

/// State owned by `App` for the custom title bar and window caption buttons.
#[derive(Clone, Copy, Debug)]
pub(super) struct TitlebarState {
    pub active: bool,
    pub hot: Option<CaptionButton>,
    pub pressed: Option<CaptionButton>,
    nc_tracking: bool,
}

impl Default for TitlebarState {
    fn default() -> Self {
        Self {
            active: true,
            hot: None,
            pressed: None,
            nc_tracking: false,
        }
    }
}

pub(super) fn is_maximized(hwnd: HWND) -> bool {
    // SAFETY: Queries whether our own window handle is maximized.
    unsafe { IsZoomed(hwnd) }.as_bool()
}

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

/// Pure hit-test logic within client coordinates `(x, y)` for the top bar and top resize edge.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hit_test_client(
    x: f32,
    y: f32,
    width: f32,
    tabs_h: f32,
    scale: f32,
    maximized: bool,
    modal_open: bool,
    tab_count: usize,
) -> Option<isize> {
    if y < 0.0 || x < 0.0 || x >= width {
        return None;
    }
    let top_border = (4.0 * scale).max(3.0);
    let corner_w = 10.0 * scale;
    if !maximized && y < top_border {
        let code = if x < corner_w {
            HTTOPLEFT
        } else if x >= width - corner_w {
            HTTOPRIGHT
        } else {
            HTTOP
        };
        return Some(code as isize);
    }
    if modal_open || y >= tabs_h {
        return Some(HTCLIENT as isize);
    }
    if let Some(btn) = caption_hit(width, x, scale) {
        let code = match btn {
            CaptionButton::Min => HTMINBUTTON,
            CaptionButton::Max => HTMAXBUTTON,
            CaptionButton::Close => HTCLOSE,
        };
        return Some(code as isize);
    }
    let strip = layout(tab_count, width, scale);
    if hit(&strip, x, scale).is_some() {
        return Some(HTCLIENT as isize);
    }
    Some(HTCAPTION as isize)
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

fn monitor_work_and_autohide(hwnd: HWND) -> Option<(RECT, RECT, [bool; 4])> {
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

/// Resize grip width along the window edges, in DIPs (inside the client area).
const RESIZE_EDGE_DIP: f32 = 6.0;
/// Corner grips are longer so diagonal resizing is easy to hit.
const RESIZE_CORNER_DIP: f32 = 12.0;

/// Sizing hit code for a client point near the left, right or bottom edge (the top edge is
/// handled by [`hit_test_client`] because it shares space with the caption).
pub(crate) fn resize_edge(x: f32, y: f32, width: f32, height: f32, scale: f32) -> Option<u32> {
    if y < (4.0 * scale).max(3.0) {
        return None;
    }
    let edge = (RESIZE_EDGE_DIP * scale).max(4.0);
    let corner = RESIZE_CORNER_DIP * scale;
    let near_left = x < edge;
    let near_right = x >= width - edge;
    let near_bottom = y >= height - edge;
    let low = y >= height - corner;
    if (near_left && low) || (near_bottom && x < corner) {
        return Some(HTBOTTOMLEFT);
    }
    if (near_right && low) || (near_bottom && x >= width - corner) {
        return Some(HTBOTTOMRIGHT);
    }
    if near_left {
        return Some(HTLEFT);
    }
    if near_right {
        return Some(HTRIGHT);
    }
    near_bottom.then_some(HTBOTTOM)
}

fn caption_from_ht(ht: usize) -> Option<CaptionButton> {
    match ht as u32 {
        HTMINBUTTON => Some(CaptionButton::Min),
        HTMAXBUTTON => Some(CaptionButton::Max),
        HTCLOSE => Some(CaptionButton::Close),
        _ => None,
    }
}

fn track_nc_leave(hwnd: HWND) -> bool {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE | TME_NONCLIENT,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    // SAFETY: Properly initialized stack `TRACKMOUSEEVENT` for our window.
    unsafe { TrackMouseEvent(&raw mut tme) }.is_ok()
}

impl App {
    pub(super) fn modal_overlay_open(&self) -> bool {
        self.confirm_open()
            || self.settings_open
            || self.shortcuts_open
            || self.menu.is_some()
            || self.launcher.is_some()
            || self.view2.tags.popup.is_some()
            || self.view2.tags.editor.is_some()
    }

    pub(super) fn titlebar_raw_message(
        &mut self,
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match msg {
            WM_NCPAINT => Some(LRESULT(0)),
            WM_NCACTIVATE => {
                let active = wparam.0 != 0;
                if active != self.titlebar.active {
                    self.titlebar.active = active;
                    self.dirty_tabs = true;
                    let _ = self.render();
                }
                Some(LRESULT(1))
            }
            WM_NCCALCSIZE if wparam.0 != 0 => {
                // SAFETY: When `wparam != 0`, Win32 passes a writable `NCCALCSIZE_PARAMS`.
                let params = unsafe { &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS) };
                // Restored: the client area is the whole window (no system frame strip around
                // it; resizing is hit-tested inside the client edges). Maximized: fit the
                // monitor work area, since Windows sizes maximized windows past the screen.
                if is_maximized(hwnd) {
                    let orig_top = params.rgrc[0].top;
                    if let Some((work, mon, ah)) = monitor_work_and_autohide(hwnd) {
                        params.rgrc[0] = clamp_maximized_rect(work, mon, ah);
                    } else {
                        // SAFETY: Fallback to the standard frame when the monitor is unknown.
                        let _ = unsafe { DefWindowProcW(hwnd, WM_NCCALCSIZE, wparam, lparam) };
                        params.rgrc[0].top = orig_top.max(params.rgrc[0].top);
                    }
                }
                Some(LRESULT(0))
            }
            WM_NCHITTEST => {
                // SAFETY: Default hit-test for anything outside our own regions.
                let def = unsafe { DefWindowProcW(hwnd, WM_NCHITTEST, wparam, lparam) };
                let max = is_maximized(hwnd);
                let (sx, sy) = mouse_point(lparam);
                let mut pt = POINT {
                    x: sx as i32,
                    y: sy as i32,
                };
                // SAFETY: Translates cursor coordinates into our window's client space.
                if unsafe { ScreenToClient(hwnd, &raw mut pt) }.as_bool() {
                    if !max {
                        if let Some(code) = resize_edge(
                            pt.x as f32,
                            pt.y as f32,
                            self.scene.width as f32,
                            self.scene.height as f32,
                            self.scene.scale,
                        ) {
                            return Some(LRESULT(code as isize));
                        }
                    }
                    if let Some(code) = hit_test_client(
                        pt.x as f32,
                        pt.y as f32,
                        self.scene.width as f32,
                        self.scene.tabs_h() as f32,
                        self.scene.scale,
                        max,
                        self.modal_overlay_open(),
                        self.tabs.len(),
                    ) {
                        return Some(LRESULT(code));
                    }
                }
                Some(def)
            }
            WM_NCMOUSEMOVE => {
                if !self.titlebar.nc_tracking {
                    self.titlebar.nc_tracking = track_nc_leave(hwnd);
                }
                let _ = self.update_hot(-1.0, -1.0);
                let next = caption_from_ht(wparam.0);
                if next != self.titlebar.hot {
                    self.titlebar.hot = next;
                    self.dirty_tabs = true;
                    let _ = self.render();
                } else if self.dirty_tabs
                    || self.dirty_toolbar
                    || self.dirty_status
                    || self.dirty_header
                {
                    let _ = self.render();
                }
                // Let `DefWindowProcW` see `HTMAXBUTTON` hover so Win11 Snap Layouts activates.
                None
            }
            WM_NCMOUSELEAVE => {
                self.titlebar.nc_tracking = false;
                if self.titlebar.hot.is_some() || self.titlebar.pressed.is_some() {
                    self.titlebar.hot = None;
                    if self.titlebar.pressed.is_none() {
                        self.dirty_tabs = true;
                        let _ = self.render();
                    }
                }
                None
            }
            WM_NCLBUTTONDOWN => {
                let btn = caption_from_ht(wparam.0)?;
                self.titlebar.pressed = Some(btn);
                self.titlebar.hot = Some(btn);
                // SAFETY: Captures mouse so release outside the button cancels cleanly.
                unsafe { SetCapture(hwnd) };
                self.dirty_tabs = true;
                let _ = self.render();
                Some(LRESULT(0))
            }
            WM_ACTIVATE => {
                let active = (wparam.0 & 0xFFFF) != 0;
                if active != self.titlebar.active {
                    self.titlebar.active = active;
                    self.dirty_tabs = true;
                    let _ = self.render();
                }
                None
            }
            _ => None,
        }
    }

    pub(super) fn on_caption_move(&mut self, x: f32, y: f32) -> bool {
        let Some(pressed) = self.titlebar.pressed else {
            if self.titlebar.hot.take().is_some() {
                self.dirty_tabs = true;
                let _ = self.render();
            }
            return false;
        };
        let over = (0.0..self.scene.tabs_h() as f32)
            .contains(&y)
            .then(|| caption_hit(self.scene.width as f32, x, self.scene.scale))
            .flatten()
            .filter(|&b| b == pressed);
        if over != self.titlebar.hot {
            self.titlebar.hot = over;
            self.dirty_tabs = true;
            let _ = self.render();
        }
        true
    }

    pub(super) fn end_caption_press(&mut self, x: f32, y: f32) -> bool {
        let Some(pressed) = self.titlebar.pressed.take() else {
            return false;
        };
        // SAFETY: Releases capture acquired in `WM_NCLBUTTONDOWN`.
        let _ = unsafe { ReleaseCapture() };
        let over = (0.0..self.scene.tabs_h() as f32)
            .contains(&y)
            .then(|| caption_hit(self.scene.width as f32, x, self.scene.scale))
            .flatten();
        self.titlebar.hot = over;
        self.dirty_tabs = true;
        if over == Some(pressed) {
            self.exec_caption_button(pressed);
        }
        let _ = self.render();
        true
    }

    fn exec_caption_button(&self, btn: CaptionButton) {
        // SAFETY: Posts standard `WM_SYSCOMMAND`/`WM_CLOSE` to our own window.
        unsafe {
            match btn {
                CaptionButton::Min => {
                    let _ = PostMessageW(
                        Some(self.hwnd),
                        WM_SYSCOMMAND,
                        WPARAM(SC_MINIMIZE as usize),
                        LPARAM(0),
                    );
                }
                CaptionButton::Max => {
                    let cmd = if is_maximized(self.hwnd) {
                        SC_RESTORE
                    } else {
                        SC_MAXIMIZE
                    };
                    let _ = PostMessageW(
                        Some(self.hwnd),
                        WM_SYSCOMMAND,
                        WPARAM(cmd as usize),
                        LPARAM(0),
                    );
                }
                CaptionButton::Close => {
                    let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "titlebar_tests.rs"]
mod tests;
