//! Incremental volume update between runs via `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`
//! (no admin required: collects touched `parent_ref`s and re-lists only those folders).

use std::collections::{HashSet, VecDeque};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::ERROR_HANDLE_EOF;
use windows::Win32::System::Ioctl::{
    FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, READ_USN_JOURNAL_DATA_V0, USN_REASON_CLOSE,
    USN_REASON_FILE_CREATE, USN_REASON_FILE_DELETE, USN_REASON_RENAME_NEW_NAME,
};
use windows::Win32::System::IO::DeviceIoControl;

use super::{list_dir_with_ids, open_root_handle};
use crate::index_rules::{is_dir_excluded_fast, SystemRules};
use crate::ntfs_index::{decode_record, query_journal, IoBuf};
use crate::ntfs_soa::{NameInterner, ATTR_DIR, ROOT_PARENT};
use crate::ntfs_store::{is_system_metafile, VolumeIndex, MFT_MASK, ROOT_REF};

pub(crate) fn update_volume_unprivileged_usn(
    vol: &mut VolumeIndex,
    skip_sys: bool,
    excludes_lower: &[String],
    cancel: &AtomicBool,
) -> bool {
    let Some(vh) = open_root_handle(&vol.drive) else {
        return false;
    };
    let Ok(journal) = query_journal(vh.0) else {
        return false;
    };
    if vol.journal_id == 0
        || journal.UsnJournalID != vol.journal_id
        || vol.next_usn < journal.LowestValidUsn
    {
        return false;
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
    let mut touched_parents: HashSet<u64> = HashSet::new();
    let mut latest_usn = vol.next_usn;

    loop {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let mut returned = 0u32;
        // SAFETY: Unprivileged USN read using directory root handle and valid aligned buffer.
        let res = unsafe {
            DeviceIoControl(
                vh.0,
                FSCTL_READ_UNPRIVILEGED_USN_JOURNAL,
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
            return false;
        }
        let n = (returned as usize).min(buf.0.len());
        if n <= 8 {
            break;
        }
        let next_usn = i64::from_le_bytes(buf.0[0..8].try_into().unwrap());
        if n == 8 || next_usn == ruj.StartUsn {
            latest_usn = next_usn;
            break;
        }
        let mut off = 8;
        while off + 4 <= n {
            let rec_len = u32::from_le_bytes(buf.0[off..off + 4].try_into().unwrap()) as usize;
            if rec_len < 60 || off + rec_len > n {
                break;
            }
            if let Some((_, pref, usn, _, _, _)) = decode_record(&buf.0[off..off + rec_len]) {
                touched_parents.insert(pref & MFT_MASK);
                if usn > latest_usn {
                    latest_usn = usn;
                }
            }
            off += rec_len;
        }
        if touched_parents.len() > 2048 {
            return false;
        }
        ruj.StartUsn = next_usn;
    }

    if touched_parents.is_empty() {
        vol.next_usn = latest_usn;
        return true;
    }
    let sys_rules = SystemRules::from_env();
    let mut queue: VecDeque<(u32, PathBuf)> = VecDeque::new();
    for pref in touched_parents {
        let pid = if pref == ROOT_REF || pref == 0 {
            ROOT_PARENT
        } else if let Some(d) = vol.find_dir_id(pref) {
            d
        } else {
            continue;
        };
        if let Some(p) = vol.resolve_parent_dir(pid) {
            queue.push_back((pid, PathBuf::from(p)));
        }
    }

    let mut interner = NameInterner::from_existing(std::mem::take(&mut vol.names));
    let mut new_dirs = false;
    while let Some((pid, dir_path)) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) {
            vol.names = interner.finish();
            return false;
        }
        if is_dir_excluded_fast(&dir_path, skip_sys, excludes_lower, &sys_rules) {
            continue;
        }
        for i in 0..vol.parent_id.len() {
            if vol.parent_id[i] == pid && vol.is_alive(i) {
                vol.mark_tombstone(i);
            }
        }
        let Some(children) = list_dir_with_ids(&dir_path) else {
            continue;
        };
        for c in children {
            if is_system_metafile(&c.name, u64::from(pid)) {
                continue;
            }
            let is_dir = (c.attrs & ATTR_DIR) != 0;
            let cp = is_dir.then(|| dir_path.join(&c.name));
            if let Some(ref subp) = cp {
                if is_dir_excluded_fast(subp, skip_sys, excludes_lower, &sys_rules) {
                    continue;
                }
            }
            let nid = interner.intern(&c.name);
            let idx = vol.parent_id.len() as u32;
            vol.parent_id.push(pid);
            vol.name_id.push(nid);
            vol.attrs.push(c.attrs);
            if is_dir {
                if c.file_ref != 0 {
                    let was_known = vol.find_dir_id(c.file_ref).is_some();
                    vol.dir_refs.push((c.file_ref, idx));
                    new_dirs = true;
                    if !was_known && !c.is_reparse {
                        if let Some(subp) = cp {
                            queue.push_back((idx, subp));
                        }
                    }
                } else if !c.is_reparse {
                    if let Some(subp) = cp {
                        queue.push_back((idx, subp));
                    }
                }
            }
        }
    }
    if new_dirs {
        vol.dir_refs.sort_unstable_by_key(|&(r, _)| r);
        vol.dir_refs.dedup_by_key(|&mut (r, _)| r);
    }
    vol.names = interner.finish();
    vol.next_usn = latest_usn;
    if vol.attrs.len() > vol.active_len().saturating_mul(2).max(1024) {
        vol.compact_tombstones();
    }
    true
}
