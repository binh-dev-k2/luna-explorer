//! Quick Preview (Space): a separate window over the main one showing the file with its
//! Windows preview handler (Word, Excel, PDF, HTML… out of process), or Luna's own preview
//! for images and text loaded in the background. Esc/Space close it; arrow keys step through.

#[path = "quicklook_paint.rs"]
mod paint;

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};

use luna_core::preview::{self, Preview};
use luna_core::preview_handler::Previewer;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetActiveWindow, SetFocus, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowRect, IsWindow, LoadCursorW,
    PostMessageW, RegisterClassExW, SetWindowTextW, IDC_ARROW, WINDOW_EX_STYLE, WM_APP, WM_CLOSE,
    WM_DESTROY, WM_KEYDOWN, WM_PAINT, WM_SIZE, WNDCLASSEXW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

/// Posted to the main window: `wparam` 0 = previous item, 1 = next, 2 = closed.
pub const WM_QL_NAV: u32 = WM_APP + 11;
/// Posted to this window when background `preview::load` completes.
const WM_QL_LOADED: u32 = WM_APP + 12;
const CLASS: PCWSTR = w!("LunaQuickPreview");

struct State {
    hwnd: HWND,
    main: HWND,
    shown_path: String,
    gen: u64,
    loading: bool,
    previewer: Option<Previewer>,
    fallback: Preview,
    tx: Sender<(u64, Preview)>,
    rx: Receiver<(u64, Preview)>,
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

/// Opens (or updates) the window for `path`. Does nothing if `path` is already shown.
pub fn show(main: HWND, path: &str, ext: &str, title: &str, is_dir: bool) {
    let same_alive = STATE.with(|s| {
        s.borrow().as_ref().is_some_and(|st| {
            st.shown_path == path
                // SAFETY: Checking whether our existing Quick Preview window is still alive.
                && unsafe { IsWindow(Some(st.hwnd)) }.as_bool()
        })
    });
    if same_alive {
        return;
    }
    register();
    // Drop any previous preview handler outside the RefCell borrow (Unload pumps COM/WM_PAINT).
    let prev = STATE.with(|s| s.borrow_mut().take());
    let (hwnd, tx, rx) = match prev {
        Some(mut st) => {
            let h = st.hwnd;
            drop(st.previewer.take());
            (h, st.tx, st.rx)
        }
        None => {
            let (tx, rx) = channel();
            (create(main), tx, rx)
        }
    };
    if hwnd.is_invalid() {
        return;
    }
    let wtitle = luna_core::path::to_wide_z(title);
    // SAFETY: Updating our own window's title.
    let _ = unsafe { SetWindowTextW(hwnd, PCWSTR(wtitle.as_ptr())) };
    let gen = next_gen();
    let previewer = (!is_dir)
        .then(|| Previewer::open(path, ext, hwnd, paint::client(hwnd)).ok())
        .flatten();
    // SAFETY: Checking whether our window was destroyed while COM pumped messages in `open`.
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        drop(previewer);
        return;
    }
    let loading = previewer.is_none() && !is_dir;
    let tx_worker = loading.then(|| tx.clone());
    let reclaim_focus = previewer.is_none();
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            hwnd,
            main,
            shown_path: path.to_owned(),
            gen,
            loading,
            previewer,
            fallback: Preview::None,
            tx,
            rx,
        });
    });
    if let Some(tx_w) = tx_worker {
        spawn_fallback(gen, path.to_owned(), ext.to_owned(), tx_w, hwnd);
    }
    if reclaim_focus {
        // SAFETY: Reclaiming keyboard focus for our Quick Preview window after dropping a handler.
        unsafe {
            if GetActiveWindow() == hwnd {
                let _ = SetFocus(Some(hwnd));
            }
        }
    }
    // SAFETY: Repainting our own window.
    let _ = unsafe { InvalidateRect(Some(hwnd), None, true) };
}

fn spawn_fallback(gen: u64, path: String, ext: String, tx: Sender<(u64, Preview)>, hwnd: HWND) {
    let hwnd_raw = hwnd.0 as usize;
    std::thread::spawn(move || {
        // SAFETY: Worker owns its COM apartment for WIC image decoding.
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let loaded = preview::load(&path, &ext, 1600);
        if init.is_ok() {
            // SAFETY: Balances the successful CoInitializeEx above.
            unsafe { CoUninitialize() };
        }
        if tx.send((gen, loaded)).is_ok() {
            // SAFETY: Posting to our own Quick Preview window from a worker thread.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd_raw as *mut c_void)),
                    WM_QL_LOADED,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    });
}

fn create(main: HWND) -> HWND {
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
            CLASS,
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

pub fn close() {
    let hwnd = STATE.with(|s| s.borrow().as_ref().map(|st| st.hwnd));
    if let Some(h) = hwnd {
        // SAFETY: Destroying our own window; WM_DESTROY clears the state.
        let _ = unsafe { DestroyWindow(h) };
    }
}

fn main_window() -> Option<HWND> {
    STATE.with(|s| s.borrow().as_ref().map(|st| st.main))
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => {
            let handler = STATE.with(|s| {
                s.try_borrow().ok().and_then(|st| {
                    st.as_ref()
                        .and_then(|st| st.previewer.as_ref().map(Previewer::raw_handler))
                })
            });
            if let Some(h) = handler {
                Previewer::resize_handler(&h, paint::client(hwnd));
            }
            // SAFETY: Repainting our own window.
            let _ = unsafe { InvalidateRect(Some(hwnd), None, true) };
            LRESULT(0)
        }
        WM_PAINT => {
            STATE.with(|s| {
                if let Ok(st) = s.try_borrow() {
                    match st.as_ref() {
                        Some(st) if st.previewer.is_none() => {
                            paint::paint(hwnd, st.loading, Some(&st.fallback));
                        }
                        _ => paint::paint(hwnd, false, None),
                    }
                } else {
                    paint::paint(hwnd, false, None);
                }
            });
            LRESULT(0)
        }
        WM_QL_LOADED => {
            let changed = STATE.with(|s| {
                let mut st = s.borrow_mut();
                let Some(st) = st.as_mut() else {
                    return false;
                };
                let mut updated = false;
                while let Ok((g, p)) = st.rx.try_recv() {
                    if accept_loaded(st.gen, st.previewer.is_some(), g) {
                        st.fallback = p;
                        st.loading = false;
                        updated = true;
                    }
                }
                updated
            });
            if changed {
                // SAFETY: Repainting our own window after background preview arrived.
                let _ = unsafe { InvalidateRect(Some(hwnd), None, true) };
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let nav = match vk {
                _ if vk == VK_ESCAPE.0 || vk == VK_SPACE.0 => {
                    // SAFETY: Destroying our own window.
                    let _ = unsafe { DestroyWindow(hwnd) };
                    return LRESULT(0);
                }
                _ if vk == VK_LEFT.0 || vk == VK_UP.0 => 0,
                _ if vk == VK_RIGHT.0 || vk == VK_DOWN.0 => 1,
                // SAFETY: Default handling for other keys.
                _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
            };
            if let Some(main) = main_window() {
                // SAFETY: Posting to Luna's main window on the same thread.
                let _ = unsafe { PostMessageW(Some(main), WM_QL_NAV, WPARAM(nav), LPARAM(0)) };
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // SAFETY: Destroying our own window.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            let st = STATE.with(|s| s.borrow_mut().take());
            if let Some(st) = st {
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
mod tests {
    use super::accept_loaded;

    #[test]
    fn discards_stale_background_previews() {
        assert!(accept_loaded(4, false, 4));
        assert!(!accept_loaded(4, false, 3), "stale generation");
        assert!(!accept_loaded(4, true, 4), "native handler took over");
    }
}
