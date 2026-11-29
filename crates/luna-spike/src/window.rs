//! Win32 window, message loop and dispatch into [`App`].

use std::cell::{Cell, RefCell};
use std::time::Instant;

use crate::app::App;
use crate::bench::Bench;
use windows::core::{w, Result, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmFlush, DwmSetWindowAttribute, DWMSBT_MAINWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW, LoadCursorW,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW, SetTimer, SetWindowPos,
    ShowWindow, TranslateMessage, CW_USEDEFAULT, IDC_ARROW, MSG, PM_REMOVE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOZORDER, SW_SHOW, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_QUIT, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_EX_APPWINDOW, WS_EX_NOREDIRECTIONBITMAP,
    WS_OVERLAPPEDWINDOW,
};

const WINDOW_DIP: (f32, f32) = (1200.0, 780.0);
const BENCH_TIMER_ID: usize = 1;
const BENCH_TIMER_MS: u32 = 500;
/// `WM_MOUSELEAVE` (winuser.h); not exported by the `windows` crate's WindowsAndMessaging module.
const WM_MOUSELEAVE: u32 = 0x02A3;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static TRACKING_LEAVE: Cell<bool> = const { Cell::new(false) };
}

/// Creates the window and runs the message loop until it closes.
pub fn run(started: Instant, bench: Option<Bench>) -> Result<()> {
    // SAFETY: Called once at startup before any window exists. Ignored if a manifest set it already.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let is_bench = bench.is_some();
    let hwnd = create_window()?;
    // SAFETY: `hwnd` was just created on this thread.
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let app = App::new(hwnd, started, dpi, bench)?;
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    let scale = dpi as f32 / 96.0;
    // SAFETY: Sizing/showing our own window; WM_SIZE is handled after the app exists.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            (WINDOW_DIP.0 * scale) as i32,
            (WINDOW_DIP.1 * scale) as i32,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        if is_bench {
            SetTimer(Some(hwnd), BENCH_TIMER_ID, BENCH_TIMER_MS, None);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    resize_from_client(hwnd);
    message_loop()
}

fn create_window() -> Result<HWND> {
    // SAFETY: Standard class registration and window creation with static strings.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("LunaNativeSpike"),
            ..Default::default()
        };
        RegisterClassExW(&raw const class);
        let ex_style: WINDOW_EX_STYLE = WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW;
        let hwnd = CreateWindowExW(
            ex_style,
            w!("LunaNativeSpike"),
            w!("Luna Explorer \u{2014} native spike"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        apply_backdrop(hwnd);
        Ok(hwnd)
    }
}

/// Dark title bar + Mica backdrop on Windows 11 (silently unavailable on Windows 10).
fn apply_backdrop(hwnd: HWND) {
    let dark = BOOL(1);
    let backdrop = DWMSBT_MAINWINDOW;
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: Pointers reference locals of the exact size passed.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size_of::<BOOL>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const backdrop).cast(),
            size_of_val(&backdrop) as u32,
        );
        let _ = DwmExtendFrameIntoClientArea(hwnd, &raw const margins);
    }
}

fn message_loop() -> Result<()> {
    let mut msg = MSG::default();
    loop {
        if with_app(|app| Ok(app.wants_frames())).unwrap_or(false) {
            // SAFETY: Standard non-blocking message pump on the UI thread.
            while unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                // SAFETY: `msg` was filled by PeekMessageW.
                unsafe {
                    let _ = TranslateMessage(&raw const msg);
                    DispatchMessageW(&raw const msg);
                }
            }
            with_app(App::tick);
            // SAFETY: Blocks until the next DWM composition (vsync pacing); no preconditions.
            let _ = unsafe { DwmFlush() };
        } else {
            // SAFETY: Blocking wait: zero CPU while idle.
            let got = unsafe { GetMessageW(&raw mut msg, None, 0, 0) };
            if got.0 <= 0 {
                return Ok(());
            }
            // SAFETY: `msg` was filled by GetMessageW.
            unsafe {
                let _ = TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }
    }
}

/// Runs `f` on the app if it exists and is not already borrowed (re-entrant messages are skipped).
fn with_app<T>(f: impl FnOnce(&mut App) -> Result<T>) -> Option<T> {
    APP.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        let app = guard.as_mut()?;
        match f(app) {
            Ok(v) => Some(v),
            Err(e) => {
                eprintln!("luna-spike: {e}");
                None
            }
        }
    })
}

fn resize_from_client(hwnd: HWND) {
    let mut rc = RECT::default();
    // SAFETY: `rc` is a local out-parameter; `hwnd` is our window.
    if unsafe { GetClientRect(hwnd, &raw mut rc) }.is_err() {
        return;
    }
    // SAFETY: Reading the DPI of our own window.
    let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
    let (w, h) = ((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32);
    with_app(|app| app.on_resize(w, h, scale));
}

fn point(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16;
    (f32::from(x), f32::from(y))
}

fn track_leave(hwnd: HWND) {
    if TRACKING_LEAVE.get() {
        return;
    }
    let mut tme = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    // SAFETY: `tme` is a properly sized local.
    if unsafe { TrackMouseEvent(&raw mut tme) }.is_ok() {
        TRACKING_LEAVE.set(true);
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: Validates the update region so Windows stops sending WM_PAINT (we draw via DComp).
            unsafe {
                BeginPaint(hwnd, &raw mut ps);
                let _ = EndPaint(hwnd, &raw const ps);
            }
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_DESTROY => {
            APP.with(|cell| cell.try_borrow_mut().map(|mut a| a.take()).ok());
            // SAFETY: Ends the message loop of this thread.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            // SAFETY: For WM_DPICHANGED, lparam points to the suggested window RECT.
            let r = unsafe { *(lparam.0 as *const RECT) };
            // SAFETY: Resizing our window; the resulting WM_SIZE re-enters normally (no borrow held).
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            resize_from_client(hwnd);
            return LRESULT(0);
        }
        WM_SIZE => {
            resize_from_client(hwnd);
            return LRESULT(0);
        }
        _ => {}
    }
    if handle(hwnd, msg, wparam, lparam) {
        return LRESULT(0);
    }
    // SAFETY: Default processing for everything we did not handle.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Input and timer messages. Returns `true` when handled.
fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    let (x, y) = point(lparam);
    match msg {
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
            with_app(|app| {
                app.on_wheel(delta);
                Ok(())
            });
        }
        WM_KEYDOWN => {
            with_app(|app| app.on_key(VIRTUAL_KEY(wparam.0 as u16)));
        }
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            with_app(|app| app.on_mouse_move(x, y));
        }
        WM_MOUSELEAVE => {
            TRACKING_LEAVE.set(false);
            with_app(App::on_mouse_leave);
        }
        WM_LBUTTONDOWN => {
            with_app(|app| app.on_left_down(x, y));
        }
        WM_LBUTTONUP => {
            with_app(|app| {
                app.on_left_up();
                Ok(())
            });
        }
        WM_TIMER if wparam.0 == BENCH_TIMER_ID => {
            if with_app(|app| Ok(app.poll_bench())).unwrap_or(false) {
                // SAFETY: Posting (not sending) avoids re-entering while the app is borrowed.
                let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            }
        }
        _ => return false,
    }
    true
}
