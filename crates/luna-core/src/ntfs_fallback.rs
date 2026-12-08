//! Non-admin parallel drive indexer (low I/O priority, reparse-safe, `FileIdBothDirectoryInfo`)
//! and incremental update between runs using `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`.

#[path = "ntfs_usn_unpriv.rs"]
mod unpriv_usn;
pub(crate) use unpriv_usn::update_volume_unprivileged_usn;

use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};

use crate::index_rules::{is_dir_excluded_fast, SystemRules};
use crate::ntfs_index::{query_journal, BgPriorityGuard, VolumeHandle};
use crate::ntfs_soa::{NameInterner, ATTR_DIR, ATTR_HIDDEN, ATTR_SYSTEM, ROOT_PARENT};
use crate::ntfs_store::{is_system_metafile, VolumeIndex, MFT_MASK};
use crate::path::to_wide_z;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_HANDLE_EOF, ERROR_NO_MORE_FILES, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FileIdBothDirectoryInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_BOTH_DIR_INFO,
    FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};

struct DirChild {
    file_ref: u64,
    attrs: u8,
    name: String,
    is_reparse: bool,
}

#[repr(C, align(8))]
struct DirInfoBuf([u8; 64 * 1024]);

pub(crate) fn open_root_handle(drive_prefix: &str) -> Option<VolumeHandle> {
    let root = format!("{drive_prefix}\\");
    let wide = to_wide_z(&root);
    // SAFETY: Opens root directory handle with FILE_READ_ATTRIBUTES + backup semantics (works non-admin).
    let h = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .ok()?;
    Some(VolumeHandle(h))
}

fn list_dir_with_ids(dir: &Path) -> Option<Vec<DirChild>> {
    let mut raw = dir.to_string_lossy().into_owned();
    if raw.len() == 2 && raw.ends_with(':') {
        raw.push('\\');
    }
    let wide = to_wide_z(&raw);
    // SAFETY: Opens directory handle with backup semantics and open-reparse-point so junctions aren't followed.
    let h = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0 | FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .ok()?;
    if h == INVALID_HANDLE_VALUE || h.is_invalid() {
        return None;
    }
    struct Guard(HANDLE);
    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: Handle opened just above.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
    let _g = Guard(h);

    let mut buf = Box::new(DirInfoBuf([0u8; 64 * 1024]));
    let mut out = Vec::with_capacity(32);
    loop {
        // SAFETY: `buf` is 8-byte aligned and sized for `FILE_ID_BOTH_DIR_INFO` records.
        let res = unsafe {
            GetFileInformationByHandleEx(
                h,
                FileIdBothDirectoryInfo,
                buf.0.as_mut_ptr().cast::<c_void>(),
                buf.0.len() as u32,
            )
        };
        if let Err(e) = res {
            let code = e.code().0 as u32;
            if code == ERROR_NO_MORE_FILES.0
                || code == ERROR_HANDLE_EOF.0
                || code == 0x8007_0012
                || code == 0x8007_0026
            {
                break;
            }
            return None;
        }
        let mut off = 0usize;
        while off + size_of::<FILE_ID_BOTH_DIR_INFO>() <= buf.0.len() {
            // SAFETY: Offset points inside valid buffer written by `GetFileInformationByHandleEx`.
            let info = unsafe { &*(buf.0.as_ptr().add(off).cast::<FILE_ID_BOTH_DIR_INFO>()) };
            let name_bytes = info.FileNameLength as usize;
            let name_u16_len = name_bytes / 2;
            let name_ptr = (&raw const info.FileName).cast::<u16>();
            let name_byte_off = off + std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);
            if name_byte_off + name_u16_len * 2 > buf.0.len() {
                break;
            }
            // SAFETY: Bounds verified above inside `buf.0`.
            let slice = unsafe { std::slice::from_raw_parts(name_ptr, name_u16_len) };
            let name = String::from_utf16_lossy(slice);
            if name != "." && name != ".." {
                let fa = info.FileAttributes;
                let mut attrs = 0u8;
                if (fa & FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
                    attrs |= ATTR_DIR;
                }
                if (fa & FILE_ATTRIBUTE_HIDDEN.0) != 0 {
                    attrs |= ATTR_HIDDEN;
                }
                if (fa & FILE_ATTRIBUTE_SYSTEM.0) != 0 {
                    attrs |= ATTR_SYSTEM;
                }
                let is_reparse = (fa & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
                out.push(DirChild {
                    file_ref: (info.FileId as u64) & MFT_MASK,
                    attrs,
                    name,
                    is_reparse,
                });
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            off += info.NextEntryOffset as usize;
        }
    }
    Some(out)
}

struct WalkState {
    parent_id: Vec<u32>,
    name_id: Vec<u32>,
    attrs: Vec<u8>,
    interner: NameInterner,
    dir_refs: Vec<(u64, u32)>,
}

struct WorkQueue {
    queue: VecDeque<(u32, PathBuf)>,
    active: usize,
}

pub(crate) fn scan_volume_parallel(
    drive_prefix: &str,
    skip_sys: bool,
    excludes_lower: &[String],
    cancel: &AtomicBool,
) -> Option<VolumeIndex> {
    let root_path = PathBuf::from(format!("{drive_prefix}\\"));
    if !root_path.is_dir() {
        return None;
    }
    let (journal_id, next_usn) = open_root_handle(drive_prefix)
        .and_then(|vh| query_journal(vh.0).ok())
        .map_or((0, 0), |j| (j.UsnJournalID, j.NextUsn));

    let sys_rules = SystemRules::from_env();
    let state = Mutex::new(WalkState {
        parent_id: Vec::with_capacity(65_536),
        name_id: Vec::with_capacity(65_536),
        attrs: Vec::with_capacity(65_536),
        interner: NameInterner::with_capacity(32_768),
        dir_refs: Vec::with_capacity(8_192),
    });
    let wq = (
        Mutex::new(WorkQueue {
            queue: VecDeque::from([(ROOT_PARENT, root_path)]),
            active: 0,
        }),
        Condvar::new(),
    );
    let threads = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(2, 6);

    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let _bg = BgPriorityGuard::enter();
                loop {
                    let item = {
                        let Ok(mut g) = wq.0.lock() else { return };
                        while g.queue.is_empty() && g.active > 0 && !cancel.load(Ordering::Relaxed)
                        {
                            g = match wq.1.wait(g) {
                                Ok(v) => v,
                                Err(_) => return,
                            };
                        }
                        if cancel.load(Ordering::Relaxed) {
                            return;
                        }
                        match g.queue.pop_front() {
                            Some(it) => {
                                g.active += 1;
                                it
                            }
                            None => return,
                        }
                    };
                    let (pid, dir_path) = item;
                    if let Some(children) = list_dir_with_ids(&dir_path) {
                        let mut subdirs = Vec::new();
                        if let Ok(mut st) = state.lock() {
                            for c in children {
                                if is_system_metafile(&c.name, u64::from(pid)) {
                                    continue;
                                }
                                let is_dir = (c.attrs & ATTR_DIR) != 0;
                                let child_path = is_dir.then(|| dir_path.join(&c.name));
                                if let Some(ref cp) = child_path {
                                    if is_dir_excluded_fast(
                                        cp,
                                        skip_sys,
                                        excludes_lower,
                                        &sys_rules,
                                    ) {
                                        continue;
                                    }
                                }
                                let nid = st.interner.intern(&c.name);
                                let idx = st.parent_id.len() as u32;
                                st.parent_id.push(pid);
                                st.name_id.push(nid);
                                st.attrs.push(c.attrs);
                                if is_dir {
                                    if c.file_ref != 0 {
                                        st.dir_refs.push((c.file_ref, idx));
                                    }
                                    if !c.is_reparse {
                                        if let Some(cp) = child_path {
                                            subdirs.push((idx, cp));
                                        }
                                    }
                                }
                            }
                        }
                        if !subdirs.is_empty() {
                            if let Ok(mut g) = wq.0.lock() {
                                for sub in subdirs {
                                    g.queue.push_back(sub);
                                }
                            }
                        }
                    }
                    if let Ok(mut g) = wq.0.lock() {
                        g.active -= 1;
                        if g.active == 0 || !g.queue.is_empty() {
                            wq.1.notify_all();
                        }
                    }
                }
            });
        }
    });

    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let st = state.into_inner().ok()?;
    let mut names = st.interner.finish();
    names.shrink_to_fit();
    let mut parent_id = st.parent_id;
    let mut name_id = st.name_id;
    let mut attrs = st.attrs;
    let mut dir_refs = st.dir_refs;
    parent_id.shrink_to_fit();
    name_id.shrink_to_fit();
    attrs.shrink_to_fit();
    dir_refs.shrink_to_fit();
    Some(VolumeIndex::from_parts(
        drive_prefix.to_owned(),
        journal_id,
        next_usn,
        parent_id,
        name_id,
        attrs,
        names,
        dir_refs,
    ))
}
