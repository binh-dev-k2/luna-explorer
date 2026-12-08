//! Elevated admin NTFS MFT/USN volume scanner and journal reader.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::ERROR_HANDLE_EOF;
use windows::Win32::System::Ioctl::{
    FSCTL_ENUM_USN_DATA, FSCTL_READ_USN_JOURNAL, MFT_ENUM_DATA_V0, READ_USN_JOURNAL_DATA_V0,
    USN_REASON_CLOSE, USN_REASON_FILE_CREATE, USN_REASON_FILE_DELETE, USN_REASON_RENAME_NEW_NAME,
};
use windows::Win32::System::IO::DeviceIoControl;

use crate::ntfs_index::{decode_record, open_volume, query_journal, IoBuf};
use crate::ntfs_soa::{NameInterner, ATTR_DIR, ROOT_PARENT};
use crate::ntfs_store::{
    is_system_metafile, UsnDelta, UsnDeltaKind, VolumeIndex, MFT_MASK, ROOT_REF,
};

pub(crate) fn scan_volume_mft(drive_prefix: &str, cancel: &AtomicBool) -> Result<VolumeIndex, u32> {
    let vh = open_volume(drive_prefix)?;
    let journal = query_journal(vh.0)?;
    let mut med = MFT_ENUM_DATA_V0 {
        StartFileReferenceNumber: 0,
        LowUsn: 0,
        HighUsn: journal.NextUsn,
    };
    let mut buf = Box::new(IoBuf([0u8; 64 * 1024]));
    let mut interner = NameInterner::with_capacity(32_768);
    let mut dir_map: HashMap<u64, u32> = HashMap::with_capacity(16_384);
    let mut dir_refs: Vec<(u64, u32)> = Vec::with_capacity(16_384);
    let mut parent_refs_tmp: Vec<u64> = Vec::with_capacity(65_536);
    let mut name_id: Vec<u32> = Vec::with_capacity(65_536);
    let mut attrs: Vec<u8> = Vec::with_capacity(65_536);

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
            if rec_len < 60 || off + rec_len > n {
                break;
            }
            if let Some((fref, pref, _, _, is_dir, name)) =
                decode_record(&buf.0[off..off + rec_len])
            {
                if !is_system_metafile(&name, pref) {
                    let fkey = fref & MFT_MASK;
                    let idx = parent_refs_tmp.len() as u32;
                    parent_refs_tmp.push(pref & MFT_MASK);
                    name_id.push(interner.intern(&name));
                    attrs.push(if is_dir { ATTR_DIR } else { 0 });
                    if is_dir {
                        dir_map.insert(fkey, idx);
                        dir_refs.push((fkey, idx));
                    }
                }
            }
            off += rec_len;
        }
    }
    let parent_id: Vec<u32> = parent_refs_tmp
        .into_iter()
        .map(|pr| match pr {
            0 | ROOT_REF => ROOT_PARENT,
            other => dir_map.get(&other).copied().unwrap_or(ROOT_PARENT),
        })
        .collect();
    drop(dir_map);
    let mut names = interner.finish();
    names.shrink_to_fit();
    name_id.shrink_to_fit();
    attrs.shrink_to_fit();
    dir_refs.shrink_to_fit();
    Ok(VolumeIndex::from_parts(
        drive_prefix.to_owned(),
        journal.UsnJournalID,
        journal.NextUsn,
        parent_id,
        name_id,
        attrs,
        names,
        dir_refs,
    ))
}

pub(crate) fn update_volume_usn(vol: &mut VolumeIndex, cancel: &AtomicBool) -> Result<(), u32> {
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
            if rec_len < 60 || off + rec_len > n {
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
