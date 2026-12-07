//! Minimal headless resident hotkey daemon for Luna Launcher (< 10 MB RAM, 0% idle CPU).
#![windows_subsystem = "windows"]

use std::process::Command;

#[path = "../../luna-core/src/hotkey.rs"]
mod hotkey;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW,
    GetMessageW, GetWindowThreadProcessId, PostMessageW, PostQuitMessage, RegisterClassW,
    TranslateMessage, HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE,
    WM_DESTROY, WM_HOTKEY, WNDCLASSW,
};

const MAIN_CLASS: PCWSTR = w!("LunaExplorerMain");
const RESIDENT_CLASS: PCWSTR = w!("LunaLauncherResident");
const MUTEX_NAME: PCWSTR = w!("Local\\LunaLauncherResidentMutex");
const WM_WAKE_LAUNCHER: u32 = WM_APP + 19;
const WM_RELOAD_HOTKEY: u32 = WM_APP + 20;
const HOTKEY_ID: i32 = 1;

fn apply_hotkey(hwnd: HWND) {
    let (enabled, spec) = hotkey::load_config();
    if enabled {
        let _ = hotkey::register(hwnd, HOTKEY_ID, spec);
    } else {
        hotkey::unregister(hwnd, HOTKEY_ID);
    }
}

struct MutexGuard(HANDLE);

impl Drop for MutexGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Handle was returned by `CreateMutexW` above.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

fn wake_or_launch_luna() {
    // SAFETY: Searches for an existing top-level Luna Explorer window by static class name.
    if let Ok(hwnd) = unsafe { FindWindowW(MAIN_CLASS, PCWSTR::null()) } {
        if !hwnd.is_invalid() {
            let mut pid = 0u32;
            // SAFETY: Reads owning process id for `hwnd` and grants it foreground activation.
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(hwnd), WM_WAKE_LAUNCHER, WPARAM(0), LPARAM(0));
            }
            return;
        }
    }
    if let Ok(self_exe) = std::env::current_exe() {
        let luna_exe = self_exe.with_file_name("luna.exe");
        if luna_exe.is_file() {
            let _ = Command::new(luna_exe).arg("--launcher").spawn();
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_ID => {
            wake_or_launch_luna();
            LRESULT(0)
        }
        WM_RELOAD_HOTKEY => {
            apply_hotkey(hwnd);
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            // SAFETY: Unregisters hotkey owned by `hwnd` and stops this thread's message loop.
            unsafe {
                let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => {
            // SAFETY: Standard fallback message handling for an empty message-only window.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn main() {
    // SAFETY: Creates a named per-session mutex to ensure a single resident daemon instance.
    let Ok(mutex) = (unsafe { CreateMutexW(None, false, MUTEX_NAME) }) else {
        return;
    };
    let _guard = MutexGuard(mutex);
    // SAFETY: `GetLastError` checks whether the mutex just opened already existed.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }

    // SAFETY: Queries current process HINSTANCE for registering a private window class.
    let Ok(hinst) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: hinst.into(),
        lpszClassName: RESIDENT_CLASS,
        ..Default::default()
    };
    // SAFETY: `RESIDENT_CLASS` and `wndproc` live for the entire process lifetime.
    if unsafe { RegisterClassW(&raw const wc) } == 0 {
        return;
    }
    // SAFETY: Creates a lightweight message-only window (`HWND_MESSAGE`) with no GDI/D3D surfaces.
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            RESIDENT_CLASS,
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinst.into()),
            None,
        )
    }) else {
        return;
    };
    apply_hotkey(hwnd);

    let mut msg = MSG::default();
    // SAFETY: Blocking `GetMessageW` sleeps at 0% CPU until `WM_HOTKEY` or `WM_CLOSE` arrives.
    while unsafe { GetMessageW(&raw mut msg, None, 0, 0) }.as_bool() {
        // SAFETY: Standard Win32 message dispatch for `msg`.
        unsafe {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
}
