//! Low-priority background NTFS MFT/USN volume indexer (skips non-NTFS drives cleanly).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "ntfs_fallback.rs"]
mod fallback;

use crate::ntfs_store::{
    is_system_metafile, IndexEntry, SearchIndex, UsnDelta, UsnDeltaKind, VolumeIndex, MFT_MASK,
};
use crate::path::to_wide_z;
use crate::places::{drives, DriveKind};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_HANDLE_EOF, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetVolumeInformationW, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{
    FSCTL_ENUM_USN_DATA, FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL, MFT_ENUM_DATA_V0,
    READ_USN_JOURNAL_DATA_V0, USN_JOURNAL_DATA_V0, USN_REASON_CLOSE, USN_REASON_FILE_CREATE,
    USN_REASON_FILE_DELETE, USN_REASON_RENAME_NEW_NAME,
};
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
struct IoBuf([u8; 64 * 1024]);

struct VolumeHandle(HANDLE);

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
struct BgPriorityGuard(bool);

impl BgPriorityGuard {
    fn enter() -> Self {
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

fn open_volume(drive_prefix: &str) -> Result<VolumeHandle, u32> {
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

fn query_journal(h: HANDLE) -> Result<USN_JOURNAL_DATA_V0, u32> {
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

fn decode_record(rec: &[u8]) -> Option<(u64, u64, i64, u32, bool, String)> {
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

fn scan_volume_mft(drive_prefix: &str, cancel: &AtomicBool) -> Result<VolumeIndex, u32> {
    let vh = open_volume(drive_prefix)?;
    let journal = query_journal(vh.0)?;
    let mut med = MFT_ENUM_DATA_V0 {
        StartFileReferenceNumber: 0,
        LowUsn: 0,
        HighUsn: journal.NextUsn,
    };
    let mut buf = Box::new(IoBuf([0u8; 64 * 1024]));
    let mut entries = Vec::with_capacity(4096);
    loop {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let mut returned = 0u32;
        // SAFETY: `med` and `buf` are valid aligned buffers on this stack/heap for synchronous IOCTL.
        let res = unsafe {
            DeviceIoControl(
                vh.0,
                FSCTL_ENUM_USN_DATA,
                Some((&raw const med).cast::<c_void>()),
                size_of::<MFT_ENUM_DATA_V0>() as u32,
                Some(buf.0.as_mut_ptr().cast::<c_void>()),
                buf.0.len() as u32,
                Some(&raw mut returned),
                None,
            )
        };
        if let Err(e) = res {
            let code = e.code().0 as u32;
            if code == ERROR_HANDLE_EOF.0 || code == 0x8007_0026 {
                break;
            }
            return Err(code);
        }
        let n = (returned as usize).min(buf.0.len());
        if n <= 8 {
            break;
        }
        med.StartFileReferenceNumber = u64::from_le_bytes(buf.0[0..8].try_into().unwrap());
        let mut off = 8;
        while off + 4 <= n {
            let rec_len = u32::from_le_bytes(buf.0[off..off + 4].try_into().unwrap()) as usize;
            if rec_len < RECORD_HDR_MIN || off + rec_len > n {
                break;
            }
            if let Some((fref, pref, _, _, is_dir, name)) =
                decode_record(&buf.0[off..off + rec_len])
            {
                if !is_system_metafile(&name, pref) {
                    entries.push(IndexEntry {
                        file_ref: fref & MFT_MASK,
                        parent_ref: pref & MFT_MASK,
                        is_dir,
                        name,
                    });
                }
            }
            off += rec_len;
        }
    }
    Ok(VolumeIndex::new(
        drive_prefix,
        journal.UsnJournalID,
        journal.NextUsn,
        entries,
    ))
}

fn update_volume_usn(vol: &mut VolumeIndex, cancel: &AtomicBool) -> Result<(), u32> {
    let vh = open_volume(&vol.drive)?;
    let journal = query_journal(vh.0)?;
    if journal.UsnJournalID != vol.journal_id || vol.next_usn < journal.LowestValidUsn {
        *vol = scan_volume_mft(&vol.drive, cancel)?;
        return Ok(());
    }
    let mut ruj = READ_USN_JOURNAL_DATA_V0 {
        StartUsn: vol.next_usn,
        ReasonMask: USN_REASON_FILE_CREATE
            | USN_REASON_FILE_DELETE
            | USN_REASON_RENAME_NEW_NAME
            | USN_REASON_CLOSE,
        ReturnOnlyOnClose: 0,
        Timeout: 0,
        BytesToWaitFor: 0,
        UsnJournalID: vol.journal_id,
    };
    let mut buf = Box::new(IoBuf([0u8; 64 * 1024]));
    let mut deltas = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let mut returned = 0u32;
        // SAFETY: `ruj` and `buf` are valid aligned buffers for synchronous USN journal read.
        let res = unsafe {
            DeviceIoControl(
                vh.0,
                FSCTL_READ_USN_JOURNAL,
                Some((&raw const ruj).cast::<c_void>()),
                size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
                Some(buf.0.as_mut_ptr().cast::<c_void>()),
                buf.0.len() as u32,
                Some(&raw mut returned),
                None,
            )
        };
        if let Err(e) = res {
            let code = e.code().0 as u32;
            if code == ERROR_HANDLE_EOF.0 || code == 0x8007_0026 {
                break;
            }
            return Err(code);
        }
        let n = (returned as usize).min(buf.0.len());
        if n <= 8 {
            break;
        }
        let next_usn = i64::from_le_bytes(buf.0[0..8].try_into().unwrap());
        if n == 8 || next_usn == ruj.StartUsn {
            vol.next_usn = next_usn;
            break;
        }
        let mut off = 8;
        while off + 4 <= n {
            let rec_len = u32::from_le_bytes(buf.0[off..off + 4].try_into().unwrap()) as usize;
            if rec_len < RECORD_HDR_MIN || off + rec_len > n {
                break;
            }
            if let Some((fref, pref, usn, reason, is_dir, name)) =
                decode_record(&buf.0[off..off + rec_len])
            {
                let kind = if (reason & USN_REASON_FILE_DELETE) != 0 {
                    UsnDeltaKind::Delete
                } else {
                    UsnDeltaKind::Upsert {
                        parent_ref: pref,
                        is_dir,
                        name,
                    }
                };
                deltas.push(UsnDelta {
                    file_ref: fref,
                    usn,
                    kind,
                });
            }
            off += rec_len;
        }
        ruj.StartUsn = next_usn;
    }
    vol.apply_deltas(&deltas);
    Ok(())
}

/// Builds or incrementally updates all NTFS fixed drives at low background I/O priority.
pub fn build_or_update(existing: Option<SearchIndex>, cancel: &AtomicBool) -> BuildReport {
    let _bg = BgPriorityGuard::enter();
    let mut skipped_non_ntfs = 0;
    let mut access_denied = 0;
    let mut out = Vec::new();
    let prev = existing.unwrap_or_default();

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
                Err(code) if is_access_denied(code) => access_denied += 1,
                Err(_) => {}
            }
        } else {
            match scan_volume_mft(&drive_prefix, cancel) {
                Ok(vol) => out.push(vol),
                Err(code) if is_access_denied(code) => access_denied += 1,
                Err(_) => {}
            }
        }
    }

    let mut used_fallback = false;
    if access_denied > 0 && out.is_empty() && !cancel.load(Ordering::Relaxed) {
        used_fallback = true;
        out = fallback::scan_user_roots(cancel);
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
