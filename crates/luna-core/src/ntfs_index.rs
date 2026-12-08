//! Low-priority background NTFS MFT/USN volume indexer (admin MFT fast path preserved;
//! non-admin uses parallel low-priority directory walker + `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "ntfs_fallback.rs"]
mod fallback;
#[path = "ntfs_mft.rs"]
mod mft;

use crate::index_rules::normalize_exclude;
use crate::ntfs_store::SearchIndex;
use crate::path::to_wide_z;
use crate::places::{drives, DriveKind};
use mft::{scan_volume_mft, update_volume_usn};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetVolumeInformationW, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{FSCTL_QUERY_USN_JOURNAL, USN_JOURNAL_DATA_V0};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};
use windows::Win32::System::IO::DeviceIoControl;

const GENERIC_READ_FLAG: u32 = 0x8000_0000;
const RECORD_HDR_MIN: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildReport {
    pub index: SearchIndex,
    pub skipped_non_ntfs: usize,
    pub access_denied: usize,
    pub used_fallback: bool,
}

#[repr(C, align(8))]
pub(crate) struct IoBuf(pub [u8; 64 * 1024]);

pub(crate) struct VolumeHandle(pub HANDLE);

impl Drop for VolumeHandle {
    fn drop(&mut self) {
        if self.0 != INVALID_HANDLE_VALUE && !self.0.is_invalid() {
            // SAFETY: Handle was returned by CreateFileW and is owned solely by VolumeHandle.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Returns `true` when `root` (e.g. `"C:\\"`) is mounted on an NTFS filesystem.
pub fn is_ntfs_volume(root: &str) -> bool {
    let wide = to_wide_z(root);
    let mut fs_name = [0u16; 32];
    // SAFETY: `wide` is NUL-terminated; `fs_name` receives the filesystem name up to 32 UTF-16 code units.
    let ok = unsafe {
        GetVolumeInformationW(
            PCWSTR(wide.as_ptr()),
            None,
            None,
            None,
            None,
            Some(&mut fs_name),
        )
    }
    .is_ok();
    if !ok {
        return false;
    }
    let len = fs_name
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(fs_name.len());
    String::from_utf16_lossy(&fs_name[..len]).eq_ignore_ascii_case("NTFS")
}

/// Drops the current thread into Windows low I/O + CPU background priority until returned guard drops.
pub(crate) struct BgPriorityGuard(bool);

impl BgPriorityGuard {
    pub(crate) fn enter() -> Self {
        // SAFETY: Adjusts only the calling worker thread's scheduling/IO priority mode.
        let ok =
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) }.is_ok();
        Self(ok)
    }
}

impl Drop for BgPriorityGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances `THREAD_MODE_BACKGROUND_BEGIN` on the same worker thread.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
        }
    }
}

pub(crate) fn open_volume(drive_prefix: &str) -> Result<VolumeHandle, u32> {
    let raw = format!(r"\\.\{drive_prefix}");
    let wide = to_wide_z(&raw);
    // SAFETY: Opens a read-only raw volume handle to enumerate NTFS USN/MFT metadata.
    let h = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ_FLAG,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    };
    match h {
        Ok(handle) => Ok(VolumeHandle(handle)),
        Err(e) => Err(e.code().0 as u32),
    }
}

pub(crate) fn query_journal(h: HANDLE) -> Result<USN_JOURNAL_DATA_V0, u32> {
    let mut out = USN_JOURNAL_DATA_V0::default();
    let mut bytes = 0u32;
    // SAFETY: Output buffer matches `USN_JOURNAL_DATA_V0` size cleanly.
    unsafe {
        DeviceIoControl(
            h,
            FSCTL_QUERY_USN_JOURNAL,
            None,
            0,
            Some((&raw mut out).cast::<c_void>()),
            size_of::<USN_JOURNAL_DATA_V0>() as u32,
            Some(&raw mut bytes),
            None,
        )
    }
    .map_err(|e| e.code().0 as u32)?;
    Ok(out)
}

pub(crate) fn decode_record(rec: &[u8]) -> Option<(u64, u64, i64, u32, bool, String)> {
    if rec.len() < RECORD_HDR_MIN {
        return None;
    }
    let major = u16::from_le_bytes([rec[4], rec[5]]);
    if major != 2 {
        return None;
    }
    let file_ref = u64::from_le_bytes(rec[8..16].try_into().ok()?);
    let parent_ref = u64::from_le_bytes(rec[16..24].try_into().ok()?);
    let usn = i64::from_le_bytes(rec[24..32].try_into().ok()?);
    let reason = u32::from_le_bytes(rec[40..44].try_into().ok()?);
    let attrs = u32::from_le_bytes(rec[52..56].try_into().ok()?);
    let name_len = u16::from_le_bytes([rec[56], rec[57]]) as usize;
    let name_off = u16::from_le_bytes([rec[58], rec[59]]) as usize;
    let name_end = name_off.checked_add(name_len)?;
    if !name_len.is_multiple_of(2) || name_end > rec.len() {
        return None;
    }
    let utf16: Vec<u16> = rec[name_off..name_end]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let name = String::from_utf16_lossy(&utf16);
    let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
    Some((file_ref, parent_ref, usn, reason, is_dir, name))
}

/// Builds or incrementally updates all NTFS fixed drives (admin MFT or non-admin parallel + unprivileged USN).
pub fn build_or_update(existing: Option<SearchIndex>, cancel: &AtomicBool) -> BuildReport {
    build_or_update_filtered(existing, false, &[], cancel)
}

pub fn build_or_update_filtered(
    existing: Option<SearchIndex>,
    skip_sys: bool,
    excludes: &[String],
    cancel: &AtomicBool,
) -> BuildReport {
    let _bg = BgPriorityGuard::enter();
    let mut skipped_non_ntfs = 0;
    let mut access_denied = 0;
    let mut used_fallback = false;
    let mut out = Vec::new();
    let prev = existing.unwrap_or_default();
    let excludes_lower: Vec<String> = excludes
        .iter()
        .map(|s| normalize_exclude(s))
        .filter(|s| !s.is_empty())
        .collect();

    for d in drives().into_iter().filter(|d| d.kind == DriveKind::Fixed) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if !is_ntfs_volume(&d.root) {
            skipped_non_ntfs += 1;
            continue;
        }
        let drive_prefix = d.root.trim_end_matches('\\').to_owned();
        if let Some(pos) = prev
            .volumes
            .iter()
            .position(|v| v.drive.eq_ignore_ascii_case(&drive_prefix))
        {
            let mut vol = prev.volumes[pos].clone();
            match update_volume_usn(&mut vol, cancel) {
                Ok(()) => out.push(vol),
                Err(code) if is_access_denied(code) => {
                    if fallback::update_volume_unprivileged_usn(
                        &mut vol,
                        skip_sys,
                        &excludes_lower,
                        cancel,
                    ) {
                        used_fallback = true;
                        out.push(vol);
                    } else if let Some(rebuilt) = fallback::scan_volume_parallel(
                        &drive_prefix,
                        skip_sys,
                        &excludes_lower,
                        cancel,
                    ) {
                        used_fallback = true;
                        out.push(rebuilt);
                    } else {
                        access_denied += 1;
                    }
                }
                Err(_) => {}
            }
        } else {
            match scan_volume_mft(&drive_prefix, cancel) {
                Ok(vol) => out.push(vol),
                Err(code) if is_access_denied(code) => {
                    if let Some(vol) = fallback::scan_volume_parallel(
                        &drive_prefix,
                        skip_sys,
                        &excludes_lower,
                        cancel,
                    ) {
                        used_fallback = true;
                        out.push(vol);
                    } else {
                        access_denied += 1;
                    }
                }
                Err(_) => {}
            }
        }
    }

    BuildReport {
        index: SearchIndex { volumes: out },
        skipped_non_ntfs,
        access_denied,
        used_fallback,
    }
}

fn is_access_denied(code: u32) -> bool {
    code == ERROR_ACCESS_DENIED.0 || code == 0x8007_0005
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ntfs_check_handles_invalid_and_real_drives() {
        assert!(!is_ntfs_volume(r"\\invalid_luna_vol\share\"));
        assert!(!is_ntfs_volume("Q:\\not_a_drive_luna\\"));
        let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let root = format!("{sys_drive}\\");
        assert!(is_ntfs_volume(&root));
    }
}
