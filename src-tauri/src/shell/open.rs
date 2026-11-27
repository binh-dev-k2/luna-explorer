use crate::error::AppError;
use crate::shell::context_menu_win::PidlGuard;
use crate::shell::sta::StaRunner;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::ptr::null_mut;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    SHObjectProperties, SHParseDisplayName, ShellExecuteExW, SEE_MASK_INVOKEIDLIST,
    SHELLEXECUTEINFOW, SHOP_FILEPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const OPEN_VERB: [u16; 5] = [b'o' as u16, b'p' as u16, b'e' as u16, b'n' as u16, 0];
const PROPERTIES_VERB: [u16; 11] = [
    b'p' as u16,
    b'r' as u16,
    b'o' as u16,
    b'p' as u16,
    b'e' as u16,
    b'r' as u16,
    b't' as u16,
    b'i' as u16,
    b'e' as u16,
    b's' as u16,
    0,
];
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

pub(crate) fn strip_extended_prefix(path: &str) -> String {
    path.strip_prefix(r"\\?\UNC\").map_or_else(
        || path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
        |unc| format!(r"\\{unc}"),
    )
}

pub(crate) fn normalize_properties_path(path: &str) -> Result<String, AppError> {
    if path.trim().is_empty() || path.contains('\0') {
        return Err(AppError::InvalidPath(path.to_owned()));
    }
    let normalized = strip_extended_prefix(path).replace('/', "\\");
    if normalized.trim().is_empty() || normalized.contains('\0') {
        return Err(AppError::InvalidPath(path.to_owned()));
    }
    Ok(normalized)
}

/// Escapes single quotes for PowerShell single-quoted string literals (`'` -> `''`).
pub fn escape_ps_single_quoted(path: &str) -> String {
    path.replace('\'', "''")
}

/// Launches Windows Terminal (falling back to PowerShell) rooted in `dir`.
pub fn open_terminal_in_dir(dir: &str) -> Result<(), AppError> {
    let trimmed = strip_extended_prefix(dir);
    if trimmed.trim().is_empty() || trimmed.contains('\0') {
        return Err(AppError::InvalidPath(dir.to_owned()));
    }
    if Command::new("wt.exe")
        .args(["-d", &trimmed])
        .spawn()
        .is_ok()
    {
        return Ok(());
    }
    let ps_cmd = format!(
        "Set-Location -LiteralPath '{}'",
        escape_ps_single_quoted(&trimmed)
    );
    Command::new("powershell.exe")
        .args(["-NoExit", "-Command", &ps_cmd])
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(|_| ())
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Opens a file or folder using the default Windows shell association on the STA thread.
pub async fn open_path(path: String, sta: &StaRunner) -> Result<(), AppError> {
    if path.trim().is_empty() || path.contains('\0') {
        return Err(AppError::InvalidPath(path));
    }
    sta.run_with_timeout("open_path", Duration::from_secs(5), move || {
        let wide_path: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            lpVerb: PCWSTR(OPEN_VERB.as_ptr()),
            lpFile: PCWSTR(wide_path.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: `wide_path` and `OPEN_VERB` stay alive for the synchronous `ShellExecuteExW` call.
        unsafe { ShellExecuteExW(&raw mut sei) }.map_err(|_| AppError::AccessDenied(path))
    })
    .await
}

/// Opens the native Windows Properties dialog for `path` without cross-window ownership coupling.
pub fn open_properties_sync(path: &str) -> Result<(), AppError> {
    let normalized = normalize_properties_path(path)?;
    let wide_path: Vec<u16> = normalized
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: `wide_path` is NUL-terminated UTF-16 and lives across the synchronous shell call.
    if unsafe {
        SHObjectProperties(
            None,
            SHOP_FILEPATH,
            PCWSTR(wide_path.as_ptr()),
            PCWSTR::null(),
        )
    }
    .as_bool()
    {
        return Ok(());
    }

    let mut pidl = null_mut();
    // SAFETY: `wide_path` is NUL-terminated; any returned `pidl` is freed by `PidlGuard`.
    unsafe { SHParseDisplayName(PCWSTR(wide_path.as_ptr()), None, &raw mut pidl, 0, None) }
        .map_err(|_| AppError::AccessDenied(normalized.clone()))?;
    let _pidl_guard = PidlGuard(pidl);
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        hwnd: HWND::default(),
        fMask: SEE_MASK_INVOKEIDLIST,
        lpVerb: PCWSTR(PROPERTIES_VERB.as_ptr()),
        lpIDList: pidl.cast(),
        lpFile: PCWSTR::null(),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `PROPERTIES_VERB` and `_pidl_guard` outlive `ShellExecuteExW`.
    unsafe { ShellExecuteExW(&raw mut sei) }.map_err(|_| AppError::AccessDenied(normalized))
}

#[cfg(test)]
mod tests {
    use super::{normalize_properties_path, strip_extended_prefix};
    use crate::error::AppError;

    #[test]
    fn strip_extended_prefix_handles_drive_unc_and_plain() {
        assert_eq!(
            strip_extended_prefix(r"\\?\C:\Users\test"),
            r"C:\Users\test"
        );
        assert_eq!(
            strip_extended_prefix(r"\\?\UNC\server\share\dir"),
            r"\\server\share\dir"
        );
        assert_eq!(strip_extended_prefix(r"D:\Work"), r"D:\Work");
    }

    #[test]
    fn normalize_properties_path_normalizes_and_validates() {
        assert_eq!(
            normalize_properties_path(r"\\?\C:\Program Files (x86)").unwrap(),
            r"C:\Program Files (x86)"
        );
        assert_eq!(normalize_properties_path("C:/").unwrap(), r"C:\");
        assert_eq!(
            normalize_properties_path(r"\\?\UNC\server\share\dir").unwrap(),
            r"\\server\share\dir"
        );
        assert!(matches!(
            normalize_properties_path(""),
            Err(AppError::InvalidPath(_))
        ));
        assert!(matches!(
            normalize_properties_path("   "),
            Err(AppError::InvalidPath(_))
        ));
        assert!(matches!(
            normalize_properties_path("C:\\foo\0bar"),
            Err(AppError::InvalidPath(_))
        ));
    }
}
