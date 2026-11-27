use crate::error::AppError;
use crate::search::mft::{
    apply_fixup, io_err, le_i64, le_u16, le_u32, le_u64, parse_mft_record,
    read_mft_record_via_fsctl, win32_err_code, ParsedMftRecord, VolumeHandle, FRN_MASK, USA_STRIDE,
};
use std::ffi::c_void;
use std::mem::size_of;
use windows::Win32::Foundation::{ERROR_JOURNAL_ENTRY_DELETED, ERROR_JOURNAL_NOT_ACTIVE};
use windows::Win32::System::Ioctl::{
    FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL, READ_USN_JOURNAL_DATA_V0, USN_JOURNAL_DATA_V0,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows::Win32::System::IO::DeviceIoControl;

const USN_BUF_WORDS: usize = 8192;
const MAX_USN_PAGES: usize = 256;

#[derive(Clone, Copy)]
pub(super) struct UsnCursor {
    pub(super) journal_id: u64,
    pub(super) next_usn: i64,
}

pub(super) struct UsnSyncState {
    pub(super) vol: VolumeHandle,
    pub(super) bytes_per_record: u32,
    pub(super) cursor: Option<UsnCursor>,
}

pub(super) fn lower_thread_priority() {
    // SAFETY: `GetCurrentThread` returns a valid pseudo-handle for the calling OS thread.
    let thread = unsafe { GetCurrentThread() };
    // SAFETY: `thread` is the calling thread; below-normal priority avoids disk/UI starvation.
    let _ = unsafe { SetThreadPriority(thread, THREAD_PRIORITY_BELOW_NORMAL) };
}

pub(super) fn query_usn_journal(vol: &VolumeHandle) -> Result<UsnCursor, AppError> {
    let (mut data, mut ret) = (USN_JOURNAL_DATA_V0::default(), 0u32);
    // SAFETY: `vol.0` is an open volume handle and `data` is valid writable output storage.
    unsafe {
        DeviceIoControl(
            vol.0,
            FSCTL_QUERY_USN_JOURNAL,
            None,
            0,
            Some((&raw mut data).cast::<c_void>()),
            size_of::<USN_JOURNAL_DATA_V0>() as u32,
            Some(&raw mut ret),
            None,
        )
    }
    .map_err(|e| io_err(&e, "FSCTL_QUERY_USN_JOURNAL"))?;
    Ok(UsnCursor {
        journal_id: data.UsnJournalID,
        next_usn: data.NextUsn,
    })
}

fn read_usn_page(
    sync: &mut UsnSyncState,
    aligned: &mut [u64],
    frns: &mut Vec<u64>,
) -> Result<bool, u32> {
    let Some(cur) = sync.cursor.as_mut() else {
        return Ok(false);
    };
    let input = READ_USN_JOURNAL_DATA_V0 {
        StartUsn: cur.next_usn,
        ReasonMask: 0xFFFF_FFFF,
        ReturnOnlyOnClose: 0,
        Timeout: 0,
        BytesToWaitFor: 0,
        UsnJournalID: cur.journal_id,
    };
    let mut ret = 0u32;
    // SAFETY: `aligned` is 8-byte aligned and sized for `USN_BUF_WORDS * 8` bytes.
    let res = unsafe {
        DeviceIoControl(
            sync.vol.0,
            FSCTL_READ_USN_JOURNAL,
            Some((&raw const input).cast::<c_void>()),
            size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
            Some(aligned.as_mut_ptr().cast::<c_void>()),
            (USN_BUF_WORDS * 8) as u32,
            Some(&raw mut ret),
            None,
        )
    };
    if let Err(err) = res {
        return Err(win32_err_code(&err));
    }
    let byte_len = (ret as usize).min(USN_BUF_WORDS * 8);
    if byte_len < 8 {
        return Ok(false);
    }
    // SAFETY: `aligned` holds initialized `u64` words covering `byte_len` bytes.
    let raw = unsafe { std::slice::from_raw_parts(aligned.as_ptr().cast::<u8>(), byte_len) };
    if let Some(next_usn) = le_i64(raw, 0) {
        cur.next_usn = next_usn;
    }
    if byte_len == 8 {
        return Ok(false);
    }
    let mut off = 8usize;
    while off + 60 <= raw.len() {
        let rec_len = le_u32(raw, off).unwrap_or(0) as usize;
        if rec_len < 60 || off + rec_len > raw.len() {
            break;
        }
        let major = le_u16(raw, off + 4).unwrap_or(0);
        if major == 2 || major == 3 {
            if let Some(frn) = le_u64(raw, off + 8) {
                frns.push(frn & FRN_MASK);
            }
        }
        off += rec_len;
    }
    Ok(true)
}

pub(super) fn collect_usn_updates(
    sync: &mut UsnSyncState,
) -> Result<Vec<(u64, Option<ParsedMftRecord>)>, bool> {
    if sync.cursor.is_none() {
        let Ok(c) = query_usn_journal(&sync.vol) else {
            return Ok(Vec::new());
        };
        sync.cursor = Some(c);
    }
    let (mut aligned, mut frns) = (vec![0u64; USN_BUF_WORDS], Vec::new());
    for _ in 0..MAX_USN_PAGES {
        match read_usn_page(sync, &mut aligned, &mut frns) {
            Ok(true) => {}
            Ok(false) => break,
            Err(c) if c == ERROR_JOURNAL_ENTRY_DELETED.0 || c == ERROR_JOURNAL_NOT_ACTIVE.0 => {
                return Err(false)
            }
            Err(_) => return Err(true),
        }
    }
    frns.sort_unstable();
    frns.dedup();
    let mut updates = Vec::with_capacity(frns.len());
    for frn in frns {
        if frn < 16 && frn != 5 {
            continue;
        }
        match read_mft_record_via_fsctl(&sync.vol, frn, sync.bytes_per_record) {
            Ok(Some(mut bytes)) => updates.push((
                frn,
                apply_fixup(&mut bytes, USA_STRIDE)
                    .then(|| parse_mft_record(&bytes, frn))
                    .flatten(),
            )),
            Ok(None) => updates.push((frn, None)),
            Err(_) => {}
        }
    }
    Ok(updates)
}
