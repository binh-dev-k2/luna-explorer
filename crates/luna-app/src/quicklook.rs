//! Quick Preview (Space): a separate window over the main one sharing Luna's D2D/DComp
//! rich preview cards (media playback, fonts, hex, signatures, markdown, ZIP, PSD) or Windows
//! preview handlers (Word, Excel, PDF, HTML…). Esc closes; arrow keys step or seek media.

#[path = "quicklook_input.rs"]
mod input;
#[path = "quicklook_keys.rs"]
mod keys;
#[path = "quicklook_load.rs"]
mod load;
#[path = "quicklook_paint.rs"]
mod paint;

use std::cell::{Cell, RefCell};
use std::sync::mpsc::{channel, Receiver, Sender};

use luna_core::preview::Preview;
use luna_core::preview_handler::Previewer;
use luna_core::FileEntry;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, IsWindow, KillTimer, LoadCursorW, PostMessageW,
    RegisterClassExW, SetWindowTextW, IDC_ARROW, WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SIZE, WM_TIMER, WM_WINDOWPOSCHANGED, WNDCLASSEXW,
};

use crate::preview_media_ctl::{MediaPlayer, MEDIA_TIMER_ID};
use crate::preview_ui_state::PreviewUiState;
use load::{on_loaded, open_pending, spawn_fallback};

/// Posted to the main window: `wparam` 0 = previous item, 1 = next, 2 = closed.
pub const WM_QL_NAV: u32 = WM_APP + 11;
/// Posted to this window when background load or async preview update completes.
const WM_QL_LOADED: u32 = WM_APP + 12;
/// Posted to this window after initial `"Opening…"` paint so COM handler activation runs cleanly.
const WM_QL_OPEN: u32 = WM_APP + 15;
const CLASS: PCWSTR = w!("LunaQuickPreview");

struct PendingOpen {
    pub gen: u64,
    pub path: String,
    pub ext: String,
    pub title: String,
    pub is_dir: bool,
    pub force_hex: bool,
}

struct LoadedPayload {
    pub gen: u64,
    pub preview: Preview,
    pub entry: Option<FileEntry>,
}

struct State {
    pub hwnd: HWND,
    pub main: HWND,
    pub shown_path: String,
    pub gen: u64,
    pub opening: bool,
    pub loading: bool,
    pub pending: Option<PendingOpen>,
    pub previewer: Option<Previewer>,
    pub fallback: Preview,
    pub entry: Option<FileEntry>,
    pub ui: PreviewUiState,
    pub player: Option<MediaPlayer>,
    pub renderer: Option<paint::QlRenderer>,
    pub gpu_monitor: isize,
    pub in_sizemove: bool,
    pub close_hot: bool,
    pub tx: Sender<LoadedPayload>,
    pub rx: Receiver<LoadedPayload>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static NEXT_GEN: Cell<u64> = const { Cell::new(0) };
}

pub fn is_open() -> bool {
    STATE.with(|s| s.borrow().is_some())
}

fn next_gen() -> u64 {
    NEXT_GEN.with(|g| {
        let next = g.get().wrapping_add(1);
        g.set(next);
        next
    })
}

fn accept_loaded(cur_gen: u64, has_handler: bool, rx_gen: u64) -> bool {
    !has_handler && rx_gen == cur_gen
}

fn accept_open(cur_gen: u64, pending_gen: u64) -> bool {
    cur_gen == pending_gen
}

fn register() {
    if REGISTERED.with(Cell::get) {
        return;
    }
    // SAFETY: Registering a window class for this module with a static name and our proc.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: module.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&raw const wc) != 0 {
            REGISTERED.with(|r| r.set(true));
        }
    }
}

/// Opens (or updates) Quick Preview for `path`. Does nothing if `path` is already shown.
pub fn show(main: HWND, path: &str, ext: &str, title: &str, is_dir: bool) {
    let same_alive = STATE.with(|s| {
        s.borrow().as_ref().is_some_and(|st| {
            // SAFETY: Checking live status of our own Quick Preview HWND.
            st.shown_path == path && unsafe { IsWindow(Some(st.hwnd)) }.as_bool()
        })
    });
    if same_alive {
        return;
    }
    register();
    let prev = STATE.with(|s| s.borrow_mut().take());
    let (hwnd, renderer, tx, rx) = match prev {
        Some(mut st) => {
            stop_media(&mut st);
            drop(st.previewer.take());
            (st.hwnd, st.renderer, st.tx, st.rx)
        }
        None => {
            let (tx, rx) = channel();
            let h = create(main);
            let r = (!h.is_invalid())
                .then(|| paint::QlRenderer::new(h).ok())
                .flatten();
            (h, r, tx, rx)
        }
    };
    if hwnd.is_invalid() {
        return;
    }
    let wtitle = luna_core::path::to_wide_z(title);
    // SAFETY: Updating our own window's title.
    let _ = unsafe { SetWindowTextW(hwnd, PCWSTR(wtitle.as_ptr())) };
    let gen = next_gen();
    let mon_raw = luna_render::monitor_for_window(hwnd).0 as isize;
    let prev_mon = STATE.with(|s| s.borrow().as_ref().map_or(mon_raw, |st| st.gpu_monitor));
    let mut ui = PreviewUiState::default();
    ui.reset_for_new_file(false);
    let pending = Some(PendingOpen {
        gen,
        path: path.to_owned(),
        ext: ext.to_owned(),
        title: title.to_owned(),
        is_dir,
        force_hex: false,
    });
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            hwnd,
            main,
            shown_path: path.to_owned(),
            gen,
            opening: !is_dir,
            loading: is_dir,
            pending,
            previewer: None,
            fallback: Preview::None,
            entry: None,
            ui,
            player: None,
            renderer,
            gpu_monitor: prev_mon,
            in_sizemove: false,
            close_hot: false,
            tx,
            rx,
        });
    });
    render_current();
    // SAFETY: Reclaims keyboard focus on open and schedules COM/fallback load cleanly.
    unsafe {
        if GetActiveWindow() == hwnd {
            let _ = SetFocus(Some(hwnd));
        }
        let _ = PostMessageW(Some(hwnd), WM_QL_OPEN, WPARAM(0), LPARAM(0));
    }
}

fn stop_media(st: &mut State) {
    if st.player.take().is_some() {
        // SAFETY: Stops media poll timer cleanly on our window.
        let _ = unsafe { KillTimer(Some(st.hwnd), MEDIA_TIMER_ID) };
        if let Some(ref r) = st.renderer {
            r.hide_video();
        }
    }
}

fn render_current() {
    STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else { return };
        if st.previewer.is_some() {
            if let Some(ref r) = st.renderer {
                r.set_visible(false);
            }
            return;
        }
        let status = st
            .opening
            .then_some("Opening\u{2026}")
            .or_else(|| st.loading.then_some("Loading\u{2026}"));
        let ui = &mut st.ui;
        let player = st.player.as_mut();
        let Some(ref mut r) = st.renderer else {
            return;
        };
        let vr = r.paint(
            st.hwnd,
            status,
            st.entry.as_ref(),
            &st.fallback,
            ui,
            player.as_deref(),
            st.close_hot,
        );
        if let (Some(pl), Some(rect)) = (player, vr) {
            let pw = (rect.right - rect.left).max(2.0).round() as u32;
            let ph = (rect.bottom - rect.top).max(2.0).round() as u32;
            let _ = pl.ensure_swapchain(&r.gpu, &r.video, pw, ph);
        }
    });
}

fn create(main: HWND) -> HWND {
    let hwnd = paint::create_window(main, CLASS);
    if !hwnd.is_invalid() {
        keys::attach(hwnd);
    }
    hwnd
}

pub fn close() {
    let hwnd = STATE.with(|s| s.borrow().as_ref().map(|st| st.hwnd));
    if let Some(h) = hwnd {
        // SAFETY: Destroying our own window; WM_DESTROY clears the state.
        let _ = unsafe { DestroyWindow(h) };
    }
}

pub fn sync_monitor_gpu(display_changed: bool) {
    let hwnd = STATE.with(|s| s.borrow().as_ref().map(|st| st.hwnd));
    if let Some(h) = hwnd {
        load::sync_monitor(h, display_changed);
    }
}

fn main_window() -> Option<HWND> {
    STATE.with(|s| s.borrow().as_ref().map(|st| st.main))
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        0x0231 => {
            load::set_dragging(hwnd, true);
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => {
            load::set_dragging(hwnd, false);
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGED => {
            load::sync_if_not_dragging(hwnd);
            // SAFETY: Let DefWindowProcW update client rect / fire WM_SIZE normally.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DISPLAYCHANGE => {
            load::sync_monitor(hwnd, true);
            LRESULT(0)
        }
        WM_SIZE => {
            load::sync_if_not_dragging(hwnd);
            let handler = STATE.with(|s| {
                s.try_borrow().ok().and_then(|g| {
                    g.as_ref()
                        .and_then(|st| st.previewer.as_ref().map(Previewer::raw_handler))
                })
            });
            if let Some(h) = handler {
                Previewer::resize_handler(&h, paint::client(hwnd));
            } else {
                render_current();
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint::consume_wm_paint(hwnd);
            render_current();
            LRESULT(0)
        }
        WM_QL_OPEN => {
            open_pending(hwnd);
            LRESULT(0)
        }
        WM_QL_LOADED => {
            on_loaded(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            input::on_timer(wparam);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = input::pt_xy(lparam);
            input::on_click(hwnd, x, y);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            input::on_lbutton_up();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = input::pt_xy(lparam);
            input::on_move(hwnd, x, y);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            input::on_wheel(wparam);
            LRESULT(0)
        }
        WM_CHAR => {
            input::on_char(wparam);
            LRESULT(0)
        }
        WM_KEYDOWN => input::on_keydown(hwnd, wparam, lparam),
        WM_CLOSE => {
            // SAFETY: Destroying our own window.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            keys::detach();
            let st = STATE.with(|s| s.borrow_mut().take());
            if let Some(mut st) = st {
                stop_media(&mut st);
                // SAFETY: Telling the main window the preview closed.
                let _ = unsafe { PostMessageW(Some(st.main), WM_QL_NAV, WPARAM(2), LPARAM(0)) };
                drop(st.previewer);
            }
            LRESULT(0)
        }
        // SAFETY: Default processing for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
#[path = "quicklook_tests.rs"]
mod tests;
