//! Network drive actions: native Map Drive dialog, interactive UNC sign-in (`WNetAddConnection3W`),
//! disconnect / force-disconnect detection, forget persistent mapping, and HKCU display labels.

use crate::path::to_wide_z;
use crate::{winreg, CoreError};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, NO_ERROR, WIN32_ERROR};
use windows::Win32::NetworkManagement::WNet::{
    WNetAddConnection3W, WNetCancelConnection2W, WNetConnectionDialog, WNetGetConnectionW,
    CONNECT_INTERACTIVE, CONNECT_PROMPT, CONNECT_UPDATE_PROFILE, NETRESOURCEW, NET_CONNECT_FLAGS,
    RESOURCETYPE_DISK,
};

const ERROR_OPEN_FILES: u32 = 2401;
const ERROR_DEVICE_IN_USE: u32 = 2404;
const ERROR_CANCELLED_WNET: u32 = 1223;
const MOUNT_POINTS2_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\MountPoints2";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisconnectOutcome {
    Disconnected,
    OpenFiles,
}

/// Shows the native Windows Map Network Drive dialog parented to `owner`.
/// Returns `Ok(true)` if connected, `Ok(false)` if cancelled.
pub fn map_network_drive(owner: Option<HWND>) -> Result<bool, CoreError> {
    // SAFETY: Standard Win32 modal network connection dialog parented to `owner`.
    let res = unsafe { WNetConnectionDialog(owner.unwrap_or_default(), RESOURCETYPE_DISK.0) };
    if res == NO_ERROR {
        Ok(true)
    } else if res == WIN32_ERROR(u32::MAX) {
        Ok(false)
    } else {
        Err(CoreError::from_win32(res.0, "Map network drive"))
    }
}

/// Shows Windows' standard interactive credential prompt (`CONNECT_INTERACTIVE | CONNECT_PROMPT`)
/// for a UNC path (`\\server\share`). Never handles or stores passwords directly.
pub fn connect_interactive(owner: Option<HWND>, remote_path: &str) -> Result<bool, CoreError> {
    let remote = share_root_unc(remote_path).unwrap_or_else(|| remote_path.trim().to_owned());
    let wide = to_wide_z(&remote);
    let mut nr = NETRESOURCEW {
        dwType: RESOURCETYPE_DISK,
        lpRemoteName: windows::core::PWSTR(wide.as_ptr().cast_mut()),
        ..Default::default()
    };
    // SAFETY: Standard interactive WNet credential prompt; `wide` outlives call.
    let res = unsafe {
        WNetAddConnection3W(
            owner,
            &raw mut nr,
            PCWSTR::null(),
            PCWSTR::null(),
            CONNECT_INTERACTIVE | CONNECT_PROMPT,
        )
    };
    if res == NO_ERROR {
        Ok(true)
    } else if res.0 == ERROR_CANCELLED_WNET {
        Ok(false)
    } else {
        Err(CoreError::from_win32(res.0, &remote))
    }
}

/// Disconnects (and optionally forgets) a mapped network drive (`Z:\`).
/// Returns `Ok(DisconnectOutcome::OpenFiles)` when `!force` and files are open.
pub fn disconnect_drive(
    root: &str,
    force: bool,
    forget: bool,
) -> Result<DisconnectOutcome, CoreError> {
    let name = drive_letter_colon(root).ok_or_else(|| CoreError::InvalidPath(root.to_owned()))?;
    let wide = to_wide_z(&name);
    let flags = if forget {
        CONNECT_UPDATE_PROFILE
    } else {
        NET_CONNECT_FLAGS(0)
    };
    // SAFETY: NUL-terminated mapped drive name (`Z:`).
    let res = unsafe { WNetCancelConnection2W(PCWSTR(wide.as_ptr()), flags, force) };
    if res == NO_ERROR {
        Ok(DisconnectOutcome::Disconnected)
    } else if !force && matches!(res.0, ERROR_OPEN_FILES | ERROR_DEVICE_IN_USE) {
        Ok(DisconnectOutcome::OpenFiles)
    } else {
        Err(CoreError::from_win32(res.0, &name))
    }
}

/// Returns the mapped UNC share name for `Z:\` (`\\server\share`) if queried via WNet.
pub fn mapped_remote_name(root: &str) -> Option<String> {
    let name = drive_letter_colon(root)?;
    let wide = to_wide_z(&name);
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    // SAFETY: Fixed writable buffer with matching character length.
    let res = unsafe {
        WNetGetConnectionW(
            PCWSTR(wide.as_ptr()),
            Some(windows::core::PWSTR(buf.as_mut_ptr())),
            &raw mut len,
        )
    };
    if res != NO_ERROR {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

/// Sets or clears the HKCU display label for a mapped network share (`_LabelFromReg`).
pub fn set_network_drive_label(
    root: &str,
    unc_hint: Option<&str>,
    label: &str,
) -> Result<(), CoreError> {
    let unc = unc_hint
        .map(str::to_owned)
        .or_else(|| mapped_remote_name(root))
        .ok_or_else(|| CoreError::InvalidPath(root.to_owned()))?;
    set_network_label_under(MOUNT_POINTS2_KEY, &unc, label)
}

/// Writes `_LabelFromReg` under `base_subkey\##server#share` in HKCU cleanly.
pub fn set_network_label_under(base_subkey: &str, unc: &str, label: &str) -> Result<(), CoreError> {
    let encoded = mountpoints2_subkey(unc).ok_or_else(|| CoreError::InvalidPath(unc.to_owned()))?;
    let subkey = format!("{base_subkey}\\{encoded}");
    let clean = label.trim();
    if clean.is_empty() {
        let _ = winreg::delete_value(&subkey, Some("_LabelFromReg"));
        Ok(())
    } else {
        winreg::set_str(&subkey, Some("_LabelFromReg"), clean)
    }
}

pub fn get_network_label_under(base_subkey: &str, unc: &str) -> Option<String> {
    let encoded = mountpoints2_subkey(unc)?;
    let subkey = format!("{base_subkey}\\{encoded}");
    winreg::get_str(&subkey, Some("_LabelFromReg"))
}

/// Formats `\\server\share` as Windows Explorer's `##server#share` MountPoints2 key name.
pub fn mountpoints2_subkey(unc: &str) -> Option<String> {
    let root = share_root_unc(unc)?;
    Some(root.replace('\\', "#"))
}

pub fn share_root_unc(path: &str) -> Option<String> {
    let rest = path.trim().strip_prefix(r"\\")?;
    let mut parts = rest.split('\\').filter(|p| !p.is_empty());
    let server = parts.next()?;
    let share = parts.next()?;
    Some(format!(r"\\{server}\{share}"))
}

fn drive_letter_colon(root: &str) -> Option<String> {
    let b = root.trim().as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        .then(|| format!("{}:", b[0].to_ascii_uppercase() as char))
}

/// Canonicalizes local, mapped network (`Z:` -> `\\server\share`), and WSL (`\\wsl.localhost` -> `\\wsl$`) paths.
pub fn canonical_unc_path(path: &str) -> String {
    canonicalize_with_mapper(path, mapped_remote_name)
}

pub(crate) fn canonicalize_with_mapper(
    path: &str,
    map_drive: impl Fn(&str) -> Option<String>,
) -> String {
    let mut s = path.trim().replace('/', "\\");
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{unc}");
    } else if let Some(loc) = s.strip_prefix(r"\\?\") {
        s = loc.to_owned();
    }
    if let Some(rest) = s
        .strip_prefix(r"\\wsl.localhost\")
        .or_else(|| s.strip_prefix(r"\\WSL.LOCALHOST\"))
    {
        s = format!(r"\\wsl$\{rest}");
    } else if s.to_ascii_lowercase().starts_with(r"\\wsl.localhost")
        && (s.len() == r"\\wsl.localhost".len())
    {
        s = r"\\wsl$".to_owned();
    }
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        if let Some(remote) = map_drive(&s[..2]) {
            let remote_clean = remote.trim_end_matches('\\');
            let tail = s[2..].trim_start_matches('\\');
            s = if tail.is_empty() {
                remote_clean.to_owned()
            } else {
                format!(r"{remote_clean}\{tail}")
            };
        }
    }
    let mut low = s.to_lowercase();
    while low.len() > 3 && low.ends_with('\\') {
        low.pop();
    }
    low
}

/// Returns `true` for UNC, WSL (`\\wsl$`, `\\wsl.localhost`), or mapped network drives that may omit watcher events.
pub fn is_non_notifying_path(path: &str) -> bool {
    let t = path.trim();
    t.starts_with(r"\\") || mapped_remote_name(t).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalizes_mapped_drive_unc_and_wsl_equivalently() {
        let map = |d: &str| {
            d.eq_ignore_ascii_case("Z:")
                .then(|| r"\\nas\share".to_owned())
        };
        assert_eq!(
            canonicalize_with_mapper(r"Z:\Projects\Alpha\", map),
            canonicalize_with_mapper(r"\\?\UNC\NAS\Share\Projects\Alpha", map)
        );
        assert_eq!(
            canonicalize_with_mapper(r"\\wsl.localhost\Ubuntu\home\user\", map),
            canonicalize_with_mapper(r"\\wsl$\Ubuntu\home\user", map)
        );
        assert!(is_non_notifying_path(r"\\wsl$\Ubuntu\home"));
        assert!(is_non_notifying_path(r"\\server\share\dir"));
    }

    #[test]
    fn maps_unc_and_persists_label_under_luna_test_hkcu() {
        assert_eq!(
            mountpoints2_subkey(r"\\fileserver\media\Movies"),
            Some("##fileserver#media".to_owned())
        );
        assert_eq!(share_root_unc(r"C:\Temp"), None);

        let base = r"Software\LunaTest\MountPoints2";
        set_network_label_under(base, r"\\nas\share", "Media NAS").unwrap();
        assert_eq!(
            get_network_label_under(base, r"\\nas\share").as_deref(),
            Some("Media NAS")
        );
        set_network_label_under(base, r"\\nas\share", "").unwrap();
        let _ = winreg::delete_tree(r"Software\LunaTest\MountPoints2");
    }
}
