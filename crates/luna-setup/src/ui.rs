//! Dark-themed native Win32 setup wizard window for Luna Explorer.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Mutex;

use luna_core::install::Layout;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EndPaint, InvalidateRect, SelectObject, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, LoadCursorW, LoadImageW, MessageBoxW, PostMessageW, PostQuitMessage,
    RegisterClassExW, SetCursor, SetWindowPos, ShowWindow, TranslateMessage, CS_DBLCLKS,
    CW_USEDEFAULT, HICON, IDC_ARROW, IDC_HAND, IMAGE_ICON, LR_DEFAULTCOLOR, MB_ICONERROR, MSG,
    SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SWP_NOMOVE, SWP_NOZORDER, SW_SHOW, WM_APP,
    WM_CREATE, WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR,
    WNDCLASSEXW, WS_CAPTION, WS_EX_APPWINDOW, WS_MINIMIZEBOX, WS_SYSMENU,
};

use crate::installer::{launch_installed, perform_user_install, pick_install_folder, InstallOpts};
use crate::paint::{draw_scene, hit_rects, sc, Hit, Phase, ViewModel};

const WM_INSTALL_DONE: u32 = WM_APP + 1;
const WIN_W: i32 = 540;
const WIN_H: i32 = 385;

struct State {
    hwnd: HWND,
    dpi: u32,
    opts: InstallOpts,
    already_installed: bool,
    phase: Phase,
    status: String,
    installed_exe: Option<PathBuf>,
    hover: Hit,
    icon_big: HICON,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

static LAST_RESULT: Mutex<Option<Result<PathBuf, String>>> = Mutex::new(None);

pub fn run_wizard(opts: InstallOpts) -> i32 {
    let already_installed = Layout::user().is_some_and(|l| l.is_installed());
    let status = if already_installed {
        "Đã phát hiện bản cài sẵn. Bấm Chọn... để đổi thư mục hoặc Cập nhật.".into()
    } else {
        "Mặc định nằm trên ổ C (không cần quyền Admin), hoặc bấm Chọn... để đổi.".into()
    };

    // SAFETY: Standard Win32 window registration and message loop on the main UI thread.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Ok(hinst) = GetModuleHandleW(None) else {
            return 1;
        };
        let load_ico = |cx, cy| {
            LoadImageW(
                Some(hinst.into()),
                PCWSTR(std::ptr::without_provenance(1)),
                IMAGE_ICON,
                GetSystemMetrics(cx),
                GetSystemMetrics(cy),
                LR_DEFAULTCOLOR,
            )
            .ok()
            .map(|h| HICON(h.0))
            .unwrap_or_default()
        };
        let icon_big = load_ico(SM_CXICON, SM_CYICON);
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hIcon: icon_big,
            hIconSm: load_ico(SM_CXSMICON, SM_CYSMICON),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("LunaSetupWindow"),
            ..Default::default()
        };
        RegisterClassExW(&raw const wc);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_APPWINDOW,
            w!("LunaSetupWindow"),
            w!("Cài đặt Luna Explorer"),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            WIN_W,
            WIN_H,
            None,
            None,
            Some(hinst.into()),
            None,
        ) else {
            return 1;
        };
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size_of::<i32>() as u32,
        );
        let dpi = GetDpiForWindow(hwnd).max(96);
        let mut win_rc = RECT {
            left: 0,
            top: 0,
            right: sc(dpi, WIN_W),
            bottom: sc(dpi, WIN_H),
        };
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let _ = AdjustWindowRectExForDpi(&raw mut win_rc, style, false, WS_EX_APPWINDOW, dpi);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            win_rc.right - win_rc.left,
            win_rc.bottom - win_rc.top,
            SWP_NOMOVE | SWP_NOZORDER,
        );
        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                hwnd,
                dpi,
                opts,
                already_installed,
                phase: Phase::Ready,
                status,
                installed_exe: None,
                hover: Hit::None,
                icon_big,
            });
        });
        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&raw mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
        msg.wParam.0 as i32
    }
}

fn hit_at(st: &State, x: i32, y: i32) -> Hit {
    let mut rc = RECT::default();
    // SAFETY: Valid owned HWND.
    unsafe {
        let _ = GetClientRect(st.hwnd, &raw mut rc);
    }
    for (hit, r) in hit_rects(st.dpi, rc.right, rc.bottom) {
        if x >= r.left && x <= r.right && y >= r.top && y <= r.bottom {
            return hit;
        }
    }
    Hit::None
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => LRESULT(0),
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            let hot = STATE.with(|s| s.borrow().as_ref().is_some_and(|st| st.hover != Hit::None));
            if hot {
                let cur = unsafe { LoadCursorW(None, IDC_HAND) }.unwrap_or_default();
                unsafe { SetCursor(Some(cur)) };
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_MOUSEMOVE => {
            let x = (lp.0 & 0xFFFF) as i16 as i32;
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    let h = hit_at(st, x, y);
                    if h != st.hover {
                        st.hover = h;
                        // SAFETY: Valid window handle owned by this thread.
                        unsafe {
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lp.0 & 0xFFFF) as i16 as i32;
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
            on_click(hwnd, x, y);
            LRESULT(0)
        }
        WM_INSTALL_DONE => {
            let res = LAST_RESULT.lock().ok().and_then(|mut g| g.take());
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    match res {
                        Some(Ok(exe)) => {
                            st.phase = Phase::Done;
                            st.installed_exe = Some(exe);
                            st.status =
                                "Cài đặt hoàn tất! Bấm Hoàn tất để mở Luna Explorer.".into();
                        }
                        Some(Err(err)) => {
                            st.phase = Phase::Failed;
                            st.status = format!("Cài đặt thất bại: {err}");
                        }
                        None => {
                            st.phase = Phase::Failed;
                            st.status = "Không nhận được kết quả cài đặt.".into();
                        }
                    }
                    // SAFETY: Valid window handle owned by this thread.
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            paint_window(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn on_click(hwnd: HWND, x: i32, y: i32) {
    enum Act {
        None,
        Browse(PathBuf),
        Start(InstallOpts),
        Finish(Option<PathBuf>, bool),
        Close,
    }
    let act = STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return Act::None;
        };
        let hit = hit_at(st, x, y);
        if st.phase == Phase::Installing {
            return Act::None;
        }
        match hit {
            Hit::BtnBrowse if st.phase != Phase::Done => {
                return Act::Browse(st.opts.dir.clone());
            }
            Hit::ChkDesktop if st.phase != Phase::Done => {
                st.opts.desktop_shortcut = !st.opts.desktop_shortcut;
            }
            Hit::ChkAutostart if st.phase != Phase::Done => {
                st.opts.autostart = !st.opts.autostart;
            }
            Hit::ChkDefaultFm if st.phase != Phase::Done => {
                st.opts.default_fm = !st.opts.default_fm;
            }
            Hit::ChkLaunch => st.opts.launch_after = !st.opts.launch_after,
            Hit::BtnSecondary => return Act::Close,
            Hit::BtnPrimary => {
                if st.phase == Phase::Done {
                    return Act::Finish(st.installed_exe.clone(), st.opts.launch_after);
                }
                st.phase = Phase::Installing;
                st.status = "Đang sao chép tệp và tạo shortcut...".into();
                // SAFETY: Repaint immediately before background install starts.
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return Act::Start(st.opts.clone());
            }
            _ => return Act::None,
        }
        // SAFETY: Valid window handle owned by this thread.
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        Act::None
    });

    match act {
        Act::None => {}
        Act::Browse(cur) => {
            if let Some(dir) = pick_install_folder(hwnd, &cur) {
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.opts.dir = dir;
                    }
                });
                // SAFETY: Valid setup window handle owned by this thread.
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
        }
        // SAFETY: Standard quit on the setup window thread.
        Act::Close => unsafe { PostQuitMessage(0) },
        Act::Finish(exe, launch) => {
            if launch {
                if let Some(p) = exe {
                    launch_installed(&p);
                }
            }
            // SAFETY: Standard quit on the setup window thread.
            unsafe { PostQuitMessage(0) };
        }
        Act::Start(opts) => {
            let hwnd_val = hwnd.0 as usize;
            std::thread::spawn(move || {
                let res = perform_user_install(HWND(hwnd_val as *mut _), &opts);
                if let Ok(mut g) = LAST_RESULT.lock() {
                    *g = Some(res);
                }
                let target = HWND(hwnd_val as *mut _);
                // SAFETY: `WM_INSTALL_DONE` notifies the UI thread of completion.
                unsafe {
                    let _ = PostMessageW(Some(target), WM_INSTALL_DONE, WPARAM(0), LPARAM(0));
                }
            });
        }
    }
}

fn paint_window(hwnd: HWND) {
    STATE.with(|s| {
        let guard = s.borrow();
        let Some(st) = guard.as_ref() else { return };
        // SAFETY: Double-buffered GDI paint strictly within BeginPaint/EndPaint.
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &raw mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &raw mut rc);
            let (w, h) = (rc.right.max(1), rc.bottom.max(1));

            let mem = CreateCompatibleDC(Some(hdc));
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            let old_bmp = SelectObject(mem, bmp.into());

            let vm = ViewModel {
                dpi: st.dpi,
                opts: &st.opts,
                already_installed: st.already_installed,
                phase: st.phase,
                status: &st.status,
                hover: st.hover,
                icon_big: st.icon_big,
            };
            draw_scene(mem, &vm, w, h);

            let _ = BitBlt(hdc, 0, 0, w, h, Some(mem), 0, 0, SRCCOPY);
            SelectObject(mem, old_bmp);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
            let _ = EndPaint(hwnd, &raw const ps);
        }
    });
}

pub fn show_error(msg: &str) {
    let wide = luna_core::path::to_wide_z(msg);
    // SAFETY: NUL-terminated error message box.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(wide.as_ptr()),
            w!("Cài đặt Luna Explorer"),
            MB_ICONERROR,
        )
    };
}
