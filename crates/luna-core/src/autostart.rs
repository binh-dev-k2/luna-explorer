//! Per-user Windows startup entry (`HKCU\...\Run\LunaLauncher`) and resident daemon helpers.

use std::path::{Path, PathBuf};

use crate::{winreg, CoreError};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowThreadProcessId, PostMessageW, HWND_MESSAGE, WM_CLOSE,
};

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const VALUE_NAME: &str = "LunaLauncher";
const RESIDENT_CLASS: PCWSTR = w!("LunaLauncherResident");

pub fn command_for(launcher_exe: &Path) -> String {
    format!("\"{}\"", launcher_exe.display())
}

pub fn default_launcher_exe() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|p| p.with_file_name("luna-launcher.exe"))
}

pub fn is_enabled(run_key: &str, launcher_exe: &Path) -> bool {
    let want = command_for(launcher_exe);
    winreg::get_str(run_key, Some(VALUE_NAME)).is_some_and(|v| v.trim().eq_ignore_ascii_case(&want))
}

pub fn set_enabled(run_key: &str, launcher_exe: &Path, on: bool) -> Result<(), CoreError> {
    if on {
        winreg::set_str(run_key, Some(VALUE_NAME), &command_for(launcher_exe))
    } else {
        winreg::delete_value(run_key, Some(VALUE_NAME))
    }
}

fn resident_hwnd() -> Option<HWND> {
    // SAFETY: Searches our own message-only window (`HWND_MESSAGE`) then top-level fallback.
    let msg_only =
        unsafe { FindWindowExW(Some(HWND_MESSAGE), None, RESIDENT_CLASS, PCWSTR::null()) }
            .ok()
            .filter(|h| !h.is_invalid());
    if msg_only.is_some() {
        return msg_only;
    }
    // SAFETY: Fallback lookup by static private class name.
    unsafe { FindWindowW(RESIDENT_CLASS, PCWSTR::null()) }
        .ok()
        .filter(|h| !h.is_invalid())
}

pub fn is_resident_running() -> bool {
    resident_hwnd().is_some()
}

fn process_image_path(pid: u32) -> Option<PathBuf> {
    // SAFETY: Queries read-only executable path for `pid`; handle is closed before returning.
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            proc,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &raw mut len,
        )
        .is_ok();
        let _ = CloseHandle(proc);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// Stops the running `luna-launcher.exe` resident window (optionally scoped to `only_in_dir`)
/// and waits briefly for its file lock to clear. Returns `true` if one was stopped.
pub fn stop_resident(only_in_dir: Option<&Path>) -> bool {
    let Some(hwnd) = resident_hwnd() else {
        return false;
    };
    let mut pid = 0u32;
    // SAFETY: Reads the owning PID of `hwnd`.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    if pid == 0 {
        return false;
    }
    if let Some(dir) = only_in_dir {
        let dir_s = dir.to_string_lossy();
        let in_dir = process_image_path(pid).is_some_and(|exe| {
            exe.parent()
                .is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(&dir_s))
        });
        if !in_dir {
            return false;
        }
    }
    // SAFETY: Opens `PROCESS_SYNCHRONIZE` handle before posting `WM_CLOSE`, then waits for exit.
    let proc = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.ok();
    // SAFETY: Sends graceful `WM_CLOSE` to our resident message-only window.
    let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    if let Some(h) = proc {
        // SAFETY: Valid process handle closed immediately afterwards.
        unsafe {
            let _ = WaitForSingleObject(h, 3000);
            let _ = CloseHandle(h);
        }
    }
    true
}

pub fn start_resident(exe: &Path) -> bool {
    exe.is_file() && std::process::Command::new(exe).spawn().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enables_and_disables_under_test_key() {
        let key = r"Software\LunaTest\autostart";
        winreg::delete_tree(key).unwrap();
        let exe = PathBuf::from(r"C:\Users\Test\AppData\Local\Luna\luna-launcher.exe");
        assert!(!is_enabled(key, &exe));
        set_enabled(key, &exe, true).unwrap();
        assert!(is_enabled(key, &exe));
        set_enabled(key, &exe, false).unwrap();
        assert!(!is_enabled(key, &exe));
        winreg::delete_tree(key).unwrap();
        winreg::prune_empty_test_root();
    }
}
