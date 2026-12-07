//! Windows Shell Namespace and WSL/Network root enumeration (`Network`, `\\wsl$`, `\\server`).
//! Runs on background worker threads so browsing Network/Linux never blocks the UI thread or
//! opens external Explorer windows.

use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::process::Command;

use crate::list::{CancelToken, FileEntry};
use crate::path::to_wide_z;
use crate::places::which_wsl;
use crate::CoreError;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, S_OK};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::SystemServices::SFGAO_FOLDER;
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET};
use windows::Win32::UI::Shell::{
    FOLDERID_NetworkFolder, IEnumIDList, ILFree, IShellFolder, SHGetDesktopFolder,
    SHGetKnownFolderIDList, SHParseDisplayName, StrRetToBufW, SHCONTF_FOLDERS, SHCONTF_NONFOLDERS,
    SHGDNF, SHGDN_FORPARSING, SHGDN_NORMAL,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const NETWORK_SHELL: &str = "shell:NetworkPlacesFolder";

pub fn is_wsl_root(path: &str) -> bool {
    let t = path.trim_end_matches('\\');
    t.eq_ignore_ascii_case(r"\\wsl$") || t.eq_ignore_ascii_case(r"\\wsl.localhost")
}

/// `true` for a bare UNC host name (`\\server`) with no share segment yet.
pub fn is_unc_server_root(path: &str) -> bool {
    if !path.starts_with(r"\\") || path.starts_with(r"\\?\") {
        return false;
    }
    path.trim_matches('\\')
        .split('\\')
        .filter(|s| !s.is_empty())
        .count()
        == 1
}

pub fn is_shell_ns(path: &str) -> bool {
    path.eq_ignore_ascii_case(NETWORK_SHELL) || is_wsl_root(path) || is_unc_server_root(path)
}

struct Pidl(*mut ITEMIDLIST);
impl Drop for Pidl {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Frees PIDL returned by Shell APIs.
            unsafe { ILFree(Some(self.0)) };
        }
    }
}

struct ComSta(bool);
impl ComSta {
    fn enter() -> Self {
        // SAFETY: Initializes STA COM on the worker thread; balanced in `Drop`.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}
impl Drop for ComSta {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances `CoInitializeEx` initialized in `enter`.
            unsafe { CoUninitialize() };
        }
    }
}

fn strret_to_string(sr: &mut STRRET, pidl: *const ITEMIDLIST) -> Option<String> {
    let mut buf = [0u16; 1024];
    // SAFETY: Converts `STRRET` from `GetDisplayNameOf` to UTF-16 string.
    unsafe { StrRetToBufW(&raw mut *sr, Some(pidl), &mut buf) }.ok()?;
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}

fn item_name(folder: &IShellFolder, child: *const ITEMIDLIST, flags: SHGDNF) -> Option<String> {
    let mut sr = STRRET::default();
    // SAFETY: Reads child display/parsing name relative to `folder`.
    unsafe { folder.GetDisplayNameOf(child, flags, &raw mut sr) }.ok()?;
    strret_to_string(&mut sr, child).filter(|s| !s.trim().is_empty())
}

fn enum_shell_pidl(
    pidl: *const ITEMIDLIST,
    folders_only: bool,
    cancel: &CancelToken,
) -> Result<Vec<(FileEntry, String)>, CoreError> {
    // SAFETY: Binds desktop folder and enumerates children under `pidl`.
    unsafe {
        let desktop = SHGetDesktopFolder().map_err(|e| CoreError::Win32 {
            code: e.code().0 as u32,
            path: "Desktop".into(),
        })?;
        let folder: IShellFolder =
            desktop
                .BindToObject(pidl, None)
                .map_err(|e| CoreError::Win32 {
                    code: e.code().0 as u32,
                    path: "ShellNamespace".into(),
                })?;
        let flags = if folders_only {
            SHCONTF_FOLDERS.0 as u32
        } else {
            (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0) as u32
        };
        let mut enum_id: Option<IEnumIDList> = None;
        if folder
            .EnumObjects(HWND::default(), flags, &raw mut enum_id)
            .is_err()
        {
            return Ok(Vec::new());
        }
        let Some(enum_id) = enum_id else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut slot = [std::ptr::null_mut::<ITEMIDLIST>(); 1];
        let mut fetched = 0u32;
        while !cancel.is_cancelled()
            && enum_id.Next(&mut slot, Some(&raw mut fetched)) == S_OK
            && fetched == 1
        {
            let child = Pidl(slot[0]);
            let Some(name) = item_name(&folder, child.0, SHGDN_NORMAL) else {
                continue;
            };
            let target =
                item_name(&folder, child.0, SHGDN_FORPARSING).unwrap_or_else(|| name.clone());
            if !seen.insert(name.to_lowercase()) {
                continue;
            }
            let mut attrs = SFGAO_FOLDER.0;
            let is_dir = (folder.GetAttributesOf(&[child.0], &raw mut attrs).is_ok()
                && (attrs & SFGAO_FOLDER.0) != 0)
                || target.starts_with(r"\\");
            out.push((
                FileEntry {
                    name,
                    size: 0,
                    modified: 0,
                    created: 0,
                    attrs: 0,
                    is_dir,
                },
                target,
            ));
        }
        Ok(out)
    }
}

pub fn parse_wsl_list_bytes(bytes: &[u8]) -> Vec<String> {
    let text = if bytes.len() >= 2 && bytes.len().is_multiple_of(2) && bytes.contains(&0) {
        let u16s: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    text.lines()
        .map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\0' || c == '\u{FEFF}'))
        .filter(|l| {
            !l.is_empty() && !l.starts_with("Windows Subsystem for Linux") && !l.contains(':')
        })
        .map(str::to_owned)
        .collect()
}

fn wsl_cli_fallback(root: &str) -> Vec<(FileEntry, String)> {
    if !which_wsl() {
        return Vec::new();
    }
    let Ok(out) = Command::new("wsl.exe")
        .args(["--list", "--quiet"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let prefix = root.trim_end_matches('\\');
    parse_wsl_list_bytes(&out.stdout)
        .into_iter()
        .map(|name| {
            let target = format!("{prefix}\\{name}");
            (
                FileEntry {
                    name,
                    size: 0,
                    modified: 0,
                    created: 0,
                    attrs: 0,
                    is_dir: true,
                },
                target,
            )
        })
        .collect()
}

/// Enumerates items inside `shell:NetworkPlacesFolder`, `\\wsl$`, `\\wsl.localhost`, or `\\server`.
pub fn list_namespace(
    path: &str,
    cancel: &CancelToken,
) -> Result<(Vec<FileEntry>, HashMap<String, String>), CoreError> {
    let _com = ComSta::enter();
    let pairs = if path.eq_ignore_ascii_case(NETWORK_SHELL) {
        // SAFETY: Queries known Network folder PIDL and frees it via `Pidl`.
        let pidl =
            unsafe { SHGetKnownFolderIDList(&FOLDERID_NetworkFolder, 0, None) }.map_err(|e| {
                CoreError::Win32 {
                    code: e.code().0 as u32,
                    path: path.to_owned(),
                }
            })?;
        let pidl = Pidl(pidl);
        enum_shell_pidl(pidl.0, false, cancel)?
    } else {
        let wide = to_wide_z(path.trim_end_matches('\\'));
        let mut raw_pidl = std::ptr::null_mut();
        // SAFETY: Parses UNC/WSL root path into a shell PIDL freed by `Pidl`.
        let hr =
            unsafe { SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &raw mut raw_pidl, 0, None) };
        let pidl = Pidl(raw_pidl);
        let mut items = if hr.is_ok() && !pidl.0.is_null() {
            enum_shell_pidl(pidl.0, is_wsl_root(path), cancel).unwrap_or_default()
        } else {
            Vec::new()
        };
        if items.is_empty() && is_wsl_root(path) && !cancel.is_cancelled() {
            items = wsl_cli_fallback(path);
        }
        items
    };
    let mut entries = Vec::with_capacity(pairs.len());
    let mut targets = HashMap::with_capacity(pairs.len());
    for (mut e, target) in pairs {
        if is_wsl_root(path) {
            e.is_dir = true;
            let wsl_target = if target.starts_with(r"\\") {
                target
            } else {
                format!("{}\\{}", path.trim_end_matches('\\'), e.name)
            };
            targets.insert(e.name.clone(), wsl_target);
        } else {
            targets.insert(e.name.clone(), target);
        }
        entries.push(e);
    }
    Ok((entries, targets))
}

/// True for `\\wsl$`, `\\wsl.localhost`, or any subfolder/distro path inside WSL.
pub fn is_wsl_path(path: &str) -> bool {
    let t = path.trim_end_matches(['\\', '/']);
    let lower = t.to_ascii_lowercase();
    lower == r"\\wsl$"
        || lower == r"\\wsl.localhost"
        || lower.starts_with(r"\\wsl$\")
        || lower.starts_with(r"\\wsl.localhost\")
}

#[cfg(test)]
mod tests {
    use super::{is_shell_ns, is_unc_server_root, is_wsl_root, parse_wsl_list_bytes};

    #[test]
    fn classifies_wsl_network_and_unc_roots() {
        assert!(is_wsl_root(r"\\wsl$"));
        assert!(is_wsl_root(r"\\wsl.localhost\"));
        assert!(!is_wsl_root(r"\\wsl$\Ubuntu"));
        assert!(is_unc_server_root(r"\\MyNAS"));
        assert!(!is_unc_server_root(r"\\MyNAS\Public"));
        assert!(is_shell_ns("shell:NetworkPlacesFolder"));
        assert!(is_shell_ns(r"\\wsl$"));
        assert!(is_shell_ns(r"\\MyNAS"));
        assert!(!is_shell_ns(r"\\MyNAS\Public"));
    }

    #[test]
    fn parses_utf16_and_utf8_wsl_list_output() {
        let utf16: Vec<u8> = "Ubuntu\r\ndocker-desktop\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(
            parse_wsl_list_bytes(&utf16),
            vec!["Ubuntu", "docker-desktop"]
        );
        assert_eq!(parse_wsl_list_bytes(b"Debian\n"), vec!["Debian"]);
    }
}
