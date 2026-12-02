//! Reusable Win32 host: window creation (DComp-friendly, Mica, per-monitor DPI), a message loop
//! that blocks when idle and paces on vsync while animating, and dispatch into a [`HostApp`].

use std::cell::{Cell, RefCell};

use windows::core::{Result, BOOL, PCWSTR};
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
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW, LoadCursorW,
    PeekMessageW, PostQuitMessage, RegisterClassExW, SetWindowPos, ShowWindow, TranslateMessage,
    CS_DBLCLKS, CW_USEDEFAULT, IDC_ARROW, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER,
    SW_SHOW, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_MOUSEMOVE, WM_PAINT, WM_QUIT, WM_SIZE,
    WNDCLASSEXW, WS_EX_APPWINDOW, WS_EX_NOREDIRECTIONBITMAP, WS_OVERLAPPEDWINDOW,
};

/// `WM_MOUSELEAVE` (winuser.h), not exported by the `windows` crate.
pub const WM_MOUSELEAVE: u32 = 0x02A3;

/// Behaviour the host drives. All methods run on the UI thread.
pub trait HostApp {
    /// `true` while frames must be produced every vsync.
    fn wants_frames(&self) -> bool;
    /// One vsync-paced animation step.
    fn tick(&mut self) -> Result<()>;
    /// Client size in physical pixels and the DPI scale (1.0 = 96 DPI).
    fn resize(&mut self, width: u32, height: u32, scale: f32) -> Result<()>;
    /// Any other message. Return `Ok(true)` when handled.
    fn message(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Result<bool>;
}

/// Pre-dispatch hook for menu messages (owner-drawn shell submenus) while a popup menu tracks.
pub type MsgHook = Box<dyn Fn(u32, WPARAM, LPARAM) -> Option<LRESULT>>;

/// Pre-dispatch hook in [`dispatch`]; returning `true` skips `TranslateMessage`/`DispatchMessageW`.
pub type PreDispatchHook = Box<dyn Fn(&MSG) -> bool>;

thread_local! {
    static MSG_HOOK: RefCell<Option<MsgHook>> = RefCell::new(None);
    static PRE_DISPATCH_HOOK: RefCell<Option<PreDispatchHook>> = RefCell::new(None);
    static APP: RefCell<Option<Box<dyn HostApp>>> = RefCell::new(None);
    static TRACKING_LEAVE: Cell<bool> = const { Cell::new(false) };
    static DEFERRED: RefCell<Vec<Box<dyn FnOnce()>>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` right after the current message returns, when the app is no longer borrowed. Use it
/// for modal loops that dispatch messages back to the window (OLE drag and drop).
pub fn defer(f: Box<dyn FnOnce()>) {
    DEFERRED.with(|d| d.borrow_mut().push(f));
}

fn run_deferred() {
    while let Some(f) = DEFERRED.with(|d| d.borrow_mut().pop()) {
        f();
    }
}

/// Installs or removes the menu-message hook (see [`MsgHook`]).
pub fn set_msg_hook(hook: Option<MsgHook>) {
    MSG_HOOK.with(|h| {
        if let Ok(mut slot) = h.try_borrow_mut() {
            *slot = hook;
        }
    });
}

/// Installs or removes the message-loop pre-dispatch hook (see [`PreDispatchHook`]).
pub fn set_pre_dispatch_hook(hook: Option<PreDispatchHook>) {
    PRE_DISPATCH_HOOK.with(|h| {
        if let Ok(mut slot) = h.try_borrow_mut() {
            *slot = hook;
        }
    });
}

/// Menu messages forwarded to [`MsgHook`]: INITMENUPOPUP, DRAWITEM, MEASUREITEM, MENUCHAR.
fn is_menu_msg(msg: u32) -> bool {
    matches!(msg, 0x0117 | 0x002B | 0x002C | 0x0120)
}

/// Creates the window, builds the app with `make(hwnd, dpi)`, and runs until the window closes.
pub fn run<A, F>(class: PCWSTR, title: PCWSTR, size_dip: (f32, f32), make: F) -> Result<()>
where
    A: HostApp + 'static,
    F: FnOnce(HWND, u32) -> Result<A>,
{
    // SAFETY: Process-wide setting applied before creating windows; ignored if already set.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let hwnd = create_window(class, title)?;
    // SAFETY: Our freshly created window.
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let app = make(hwnd, dpi)?;
    APP.with(|cell| *cell.borrow_mut() = Some(Box::new(app)));
    let scale = dpi as f32 / 96.0;
    // SAFETY: Sizing and showing our own window.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            (size_dip.0 * scale) as i32,
            (size_dip.1 * scale) as i32,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    resize_from_client(hwnd);
    message_loop()
}

fn create_window(class: PCWSTR, title: PCWSTR) -> Result<HWND> {
    // SAFETY: Standard registration/creation; `class`/`title` are static wide strings from callers.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&raw const wc);
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW,
            class,
            title,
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

/// Dark or light caption buttons/title bar to match the app theme.
pub fn set_dark_titlebar(hwnd: HWND, dark: bool) {
    let value = BOOL(i32::from(dark));
    // SAFETY: Pointer references a local BOOL of the declared size.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const value).cast(),
            size_of::<BOOL>() as u32,
        )
    };
}

fn apply_backdrop(hwnd: HWND) {
    crate::palette::refresh();
    let dark = BOOL(i32::from(crate::palette::is_dark()));
    let backdrop = DWMSBT_MAINWINDOW;
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: Pointers reference locals of the declared sizes. Failures (Windows 10) are harmless.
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
        if with_app(|a| Ok(a.wants_frames())).unwrap_or(false) {
            // SAFETY: Non-blocking pump on the UI thread.
            while unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                dispatch(&msg);
            }
            with_app(|a| a.tick());
            // SAFETY: Waits for the next DWM composition (vsync pacing).
            let _ = unsafe { DwmFlush() };
        } else {
            // SAFETY: Blocking wait keeps idle CPU at zero.
            if unsafe { GetMessageW(&raw mut msg, None, 0, 0) }.0 <= 0 {
                return Ok(());
            }
            dispatch(&msg);
        }
    }
}

fn dispatch(msg: &MSG) {
    let handled = PRE_DISPATCH_HOOK.with(|h| {
        h.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|f| f(msg)))
            .unwrap_or(false)
    });
    if handled {
        return;
    }
    // SAFETY: `msg` was filled by Get/PeekMessageW.
    unsafe {
        let _ = TranslateMessage(msg);
        DispatchMessageW(msg);
    }
}

/// Runs `f` on the app unless it is missing or already borrowed (re-entrant message).
fn with_app<T>(f: impl FnOnce(&mut dyn HostApp) -> Result<T>) -> Option<T> {
    APP.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        let app = guard.as_mut()?;
        f(app.as_mut()).map_err(|e| trace_error(&e)).ok()
    })
}

fn resize_from_client(hwnd: HWND) {
    let mut rc = RECT::default();
    // SAFETY: Local out-parameter for our own window.
    if unsafe { GetClientRect(hwnd, &raw mut rc) }.is_err() {
        return;
    }
    // SAFETY: Reading our window's DPI.
    let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
    let (w, h) = ((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32);
    if w > 0 && h > 0 {
        with_app(|a| a.resize(w, h, scale));
    }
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
    // SAFETY: Properly sized local struct.
    if unsafe { TrackMouseEvent(&raw mut tme) }.is_ok() {
        TRACKING_LEAVE.set(true);
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if is_menu_msg(msg) {
        let hooked = MSG_HOOK.with(|h| {
            h.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().and_then(|f| f(msg, wparam, lparam)))
        });
        if let Some(r) = hooked {
            return r;
        }
    }
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: Validate the region; all drawing goes through DirectComposition.
            unsafe {
                BeginPaint(hwnd, &raw mut ps);
                let _ = EndPaint(hwnd, &raw const ps);
            }
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_DESTROY => {
            APP.with(|cell| cell.try_borrow_mut().map(|mut a| a.take()).ok());
            // SAFETY: Ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            // SAFETY: lparam points to the suggested RECT for this message.
            let r = unsafe { *(lparam.0 as *const RECT) };
            // SAFETY: Resizing our own window; no app borrow is held here.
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
        WM_MOUSEMOVE => track_leave(hwnd),
        WM_MOUSELEAVE => TRACKING_LEAVE.set(false),
        _ => {}
    }
    trace_msg(msg);
    let handled = with_app(|a| a.message(hwnd, msg, wparam, lparam)).unwrap_or(false);
    run_deferred();
    if handled {
        return LRESULT(0);
    }
    // SAFETY: Default handling for unprocessed messages.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Signed client coordinates from a mouse message's `lparam`.
pub fn mouse_point(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16;
    (f32::from(x), f32::from(y))
}

/// Reports an app error: always to stderr, and to `luna-trace.log` when `LUNA_TRACE` is set.
fn trace_error(e: &windows::core::Error) {
    use std::io::Write;
    eprintln!("luna: {e}");
    if std::env::var_os("LUNA_TRACE").is_some() {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("luna-trace.log")
        {
            let _ = writeln!(f, "ERROR {e} ({:?})", e.code());
        }
    }
}

/// Debug aid: when `LUNA_TRACE` is set, appends every dispatched message id to `luna-trace.log`.
fn trace_msg(msg: u32) {
    use std::io::Write;
    thread_local! { static ON: bool = std::env::var_os("LUNA_TRACE").is_some(); }
    if !ON.with(|on| *on) {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("luna-trace.log")
    {
        let _ = writeln!(f, "{:?} 0x{msg:04X}", std::time::SystemTime::now());
    }
}

#[cfg(test)]
mod tests {
    use super::mouse_point;
    use windows::Win32::Foundation::LPARAM;

    #[test]
    fn decodes_signed_mouse_coordinates() {
        assert_eq!(mouse_point(LPARAM(0x0020_0010)), (16.0, 32.0));
        assert_eq!(mouse_point(LPARAM(0xFFFF_FFFE)), (-2.0, -1.0));
    }
}
