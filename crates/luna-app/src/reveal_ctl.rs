//! Single-instance `--select` / `/select,` IPC (`WM_COPYDATA`), window activation, and
//! unified open-folder + highlight + center-scroll helper for Search, Tags, Launcher, and shell calls.

use std::ffi::c_void;

use super::*;
use luna_core::shell_windows::LaunchTarget;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, FindWindowW, GetForegroundWindow,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SendMessageTimeoutW, SetForegroundWindow,
    SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_RESTORE, SW_SHOW, WM_COPYDATA,
};

pub(crate) const LUNA_COPYDATA_OPEN: usize = 0x4C55_4E41;
const MAX_IPC_BYTES: usize = 16 * 1024;

fn norm_dir_key(p: &str) -> &str {
    let t = p.trim();
    if t.len() == 3 && t.as_bytes()[1] == b':' && t.as_bytes()[2] == b'\\' {
        t
    } else {
        t.trim_end_matches('\\')
    }
}

fn same_dir(a: &str, b: &str) -> bool {
    norm_dir_key(a).eq_ignore_ascii_case(norm_dir_key(b))
}

pub(crate) fn encode_ipc_payload(target: &LaunchTarget) -> Option<String> {
    match target {
        LaunchTarget::SelectFile { dir, name } => Some(format!("SELECT\t{dir}\t{name}")),
        LaunchTarget::Folder(dir) => Some(format!("FOLDER\t{dir}")),
        LaunchTarget::DefaultHome => None,
    }
}

pub(crate) fn decode_ipc_payload(raw: &str) -> Option<LaunchTarget> {
    if let Some(rest) = raw.strip_prefix("SELECT\t") {
        let (dir, name) = rest.split_once('\t')?;
        return Some(LaunchTarget::SelectFile {
            dir: dir.to_owned(),
            name: name.to_owned(),
        });
    }
    raw.strip_prefix("FOLDER\t")
        .filter(|d| !d.is_empty())
        .map(|d| LaunchTarget::Folder(d.to_owned()))
}

/// Forwards a folder or `--select` / `/select,` launch to an already-open Luna Explorer window.
pub(crate) fn try_forward_launch(target: &LaunchTarget) -> bool {
    let Some(payload) = encode_ipc_payload(target) else {
        return false;
    };
    // SAFETY: Finds top-level Luna Explorer window by static class name and sends UTF-8 COPYDATA.
    let Ok(hwnd) = (unsafe { FindWindowW(w!("LunaExplorerMain"), PCWSTR::null()) }) else {
        return false;
    };
    if hwnd.0.is_null() || !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return false;
    }
    let mut pid = 0u32;
    // SAFETY: Queries owner PID of `hwnd` and permits it to take foreground focus.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
        if pid != 0 {
            let _ = AllowSetForegroundWindow(pid);
        }
    }
    let bytes = payload.as_bytes();
    let cds = COPYDATASTRUCT {
        dwData: LUNA_COPYDATA_OPEN,
        cbData: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
        lpData: bytes.as_ptr().cast_mut().cast::<c_void>(),
    };
    let mut res = 0usize;
    // SAFETY: `SendMessageTimeoutW` completes (or aborts if hung) before `bytes` and `cds` drop.
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&raw const cds as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            2000,
            Some(&raw mut res),
        )
    };
    sent.0 != 0 && res != 0
}

impl App {
    pub(super) fn activate_window(&self) {
        // SAFETY: Restores, shows, and raises Luna Explorer's own HWND to foreground.
        unsafe {
            let cmd = if IsIconic(self.hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            let _ = ShowWindow(self.hwnd, cmd);
            let _ = BringWindowToTop(self.hwnd);
            let _ = SetForegroundWindow(self.hwnd);
            if GetForegroundWindow() != self.hwnd {
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
                let _ = SetWindowPos(self.hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
                let _ = BringWindowToTop(self.hwnd);
                let _ = SetForegroundWindow(self.hwnd);
            }
            let _ = SetActiveWindow(self.hwnd);
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    pub(super) fn handle_copydata(&mut self, lparam: LPARAM) -> Option<LRESULT> {
        if lparam.0 == 0 {
            return None;
        }
        // SAFETY: During `WM_COPYDATA`, `lparam` points to a valid `COPYDATASTRUCT`.
        let cds = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
        if cds.dwData != LUNA_COPYDATA_OPEN || cds.lpData.is_null() {
            return None;
        }
        let len = (cds.cbData as usize).min(MAX_IPC_BYTES);
        // SAFETY: `lpData` stays valid for `cbData` bytes across `SendMessageTimeoutW(WM_COPYDATA)`.
        let slice = unsafe { std::slice::from_raw_parts(cds.lpData.cast::<u8>(), len) };
        let Ok(raw) = std::str::from_utf8(slice) else {
            return Some(LRESULT(0));
        };
        let Some(target) = decode_ipc_payload(raw) else {
            return Some(LRESULT(0));
        };
        self.settings_open = false;
        self.shortcuts_open = false;
        self.launcher = None;
        let _ = self.dismiss_menu();
        self.activate_window();
        match target {
            LaunchTarget::SelectFile { dir, name } => {
                self.open_and_reveal(dir, name, true, true);
            }
            LaunchTarget::Folder(dir) => {
                if !self.switch_to_open_tab_dir(&dir) {
                    if self.is_home() && self.tabs.len() == 1 {
                        self.navigate(dir, true);
                    } else {
                        let _ = self.new_tab(dir, true);
                    }
                }
            }
            LaunchTarget::DefaultHome => {}
        }
        self.dirty_chrome = true;
        self.request_frame();
        Some(LRESULT(1))
    }

    fn switch_to_open_tab_dir(&mut self, dir: &str) -> bool {
        if !self.is_home()
            && !self.is_recycle()
            && !self.is_tag_view()
            && self.model.searching.is_none()
            && same_dir(&self.model.path, dir)
        {
            return true;
        }
        let found = self
            .tabs
            .iter()
            .enumerate()
            .find_map(|(i, slot)| slot.as_ref().filter(|t| same_dir(t.path(), dir)).map(|_| i));
        if let Some(i) = found {
            let _ = self.switch_tab(i);
            return true;
        }
        false
    }

    /// Opens `dir` (reusing the active view or tab when appropriate), activates the window,
    /// highlights/focuses `name`, and scrolls so `name` is centered cleanly in view.
    pub(super) fn open_and_reveal(
        &mut self,
        dir: String,
        name: String,
        new_tab_if_diff: bool,
        activate: bool,
    ) {
        if activate {
            self.activate_window();
        }
        let _ = self.dismiss_filter_popup();
        self.model.filter_error = None;
        self.search_active = false;

        let already_in_dir = !self.is_home()
            && !self.is_recycle()
            && !self.is_tag_view()
            && self.model.searching.is_none()
            && !self.model.is_busy()
            && same_dir(&self.model.path, &dir);

        if already_in_dir && !name.is_empty() {
            if !self.model.filter().is_empty() {
                self.model.set_filter("");
                self.view2.search_field.set_text("");
                self.rebuild_groups();
            }
            if let Some(idx) = self
                .model
                .entries
                .iter()
                .position(|e| e.name.eq_ignore_ascii_case(&name))
            {
                self.sel.click(idx);
                self.vp.row_h = self.row_height();
                self.vp.count = self.virtual_rows();
                if let Some(row) = self.row_of(idx) {
                    self.vp.center_on(row);
                }
                if self.is_columns_view() {
                    self.reveal_in_active_miller_col(&name);
                }
                self.update_preview();
                self.dirty_list = true;
                self.dirty_chrome = true;
                self.request_frame();
                return;
            }
        }

        if new_tab_if_diff {
            if self.switch_to_open_tab_dir(&dir) {
                let need_reload = self.model.searching.is_some()
                    || (!self.model.is_busy()
                        && !name.is_empty()
                        && !self
                            .model
                            .entries
                            .iter()
                            .any(|e| e.name.eq_ignore_ascii_case(&name)));
                if need_reload {
                    self.navigate(dir, true);
                } else if !self.model.is_busy() && !self.model.filter().is_empty() {
                    self.model.set_filter("");
                    self.view2.search_field.set_text("");
                    self.rebuild_groups();
                }
            } else if self.is_home() && self.tabs.len() == 1 {
                self.navigate(dir, true);
            } else {
                let _ = self.new_tab(dir, true);
            }
        } else if !already_in_dir {
            self.navigate(dir, true);
        }
        if !name.is_empty() {
            if self.model.is_busy() {
                self.restore = Some(Restore {
                    offset: 0.0,
                    names: vec![name.clone()],
                    focus: Some(name.clone()),
                    reveal: true,
                });
                if self.is_columns_view() {
                    self.reveal_in_active_miller_col(&name);
                }
            } else if let Some(idx) = self
                .model
                .entries
                .iter()
                .position(|e| e.name.eq_ignore_ascii_case(&name))
            {
                self.sel.click(idx);
                self.vp.row_h = self.row_height();
                self.vp.count = self.virtual_rows();
                if let Some(row) = self.row_of(idx) {
                    self.vp.center_on(row);
                }
                if self.is_columns_view() {
                    self.reveal_in_active_miller_col(&name);
                }
                self.update_preview();
                self.dirty_list = true;
                self.dirty_chrome = true;
            }
        }
        self.request_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_ipc_payload, encode_ipc_payload, same_dir};
    use luna_core::shell_windows::LaunchTarget;

    #[test]
    fn round_trips_copydata_ipc_payloads() {
        let sel = LaunchTarget::SelectFile {
            dir: r"D:\Download".into(),
            name: "24122024.rar".into(),
        };
        let enc = encode_ipc_payload(&sel).unwrap();
        assert_eq!(decode_ipc_payload(&enc), Some(sel));

        let fld = LaunchTarget::Folder(r"C:\Windows".into());
        let enc_f = encode_ipc_payload(&fld).unwrap();
        assert_eq!(decode_ipc_payload(&enc_f), Some(fld));
        assert_eq!(encode_ipc_payload(&LaunchTarget::DefaultHome), None);
        assert!(same_dir(r"D:\Download\", r"d:\download"));
        assert!(same_dir(r"D:\", r"d:\"));
    }
}
