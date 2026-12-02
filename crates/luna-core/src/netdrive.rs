//! Map Network Drive via Windows' native `WNetConnectionDialog`.

use crate::CoreError;
use windows::Win32::Foundation::{HWND, NO_ERROR, WIN32_ERROR};
use windows::Win32::NetworkManagement::WNet::{WNetConnectionDialog, RESOURCETYPE_DISK};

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
