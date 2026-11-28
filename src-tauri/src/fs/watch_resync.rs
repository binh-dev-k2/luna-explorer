use crate::error::AppError;
use crate::fs::list::{decode_wide_cstr, stat_entry, stream_dir_sync, BATCH_SIZE};
use crate::model::{CancelToken, DirChangeEvent, FileEntry};
use std::collections::HashMap;
use std::ptr::read_unaligned;
use std::slice;
use windows::Win32::Foundation::ERROR_NOTIFY_ENUM_DIR;
use windows::Win32::Storage::FileSystem::{
    FILE_ACTION_ADDED, FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_NEW_NAME,
    FILE_ACTION_RENAMED_OLD_NAME, FILE_NOTIFY_INFORMATION,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PendingKind {
    Added,
    Removed,
    Modified,
}

/// Returns `true` when `ReadDirectoryChangesW` indicates a notification buffer overflow
/// (0 bytes transferred on success, or `ERROR_NOTIFY_ENUM_DIR`).
pub fn should_full_resync(ok: bool, err_code: u32, bytes: u32) -> bool {
    (ok && bytes == 0) || (!ok && err_code == ERROR_NOTIFY_ENUM_DIR.0)
}

/// Captures a snapshot of immediate entries in `extended_dir` via Win32 `FindFirstFileExW`.
pub fn snapshot_dir_entries(extended_dir: &str) -> Result<HashMap<String, FileEntry>, AppError> {
    let cancel = CancelToken::new();
    let mut entries = HashMap::new();
    stream_dir_sync(extended_dir, 0, BATCH_SIZE, &cancel, |batch| {
        for entry in batch.entries {
            entries.insert(entry.name.to_lowercase(), entry);
        }
        Ok(())
    })?;
    Ok(entries)
}

/// Computes an incremental `DirChangeEvent` between two full-directory snapshots.
pub fn diff_dir_snapshots(
    prev: &HashMap<String, FileEntry>,
    next: &HashMap<String, FileEntry>,
    display_path: &str,
) -> Option<DirChangeEvent> {
    let mut added = Vec::new();
    let mut modified = Vec::new();
    let mut removed = Vec::new();

    for (key, next_entry) in next {
        match prev.get(key) {
            None => added.push(next_entry.clone()),
            Some(prev_entry)
                if prev_entry.name != next_entry.name
                    || prev_entry.is_dir != next_entry.is_dir
                    || prev_entry.size != next_entry.size
                    || prev_entry.modified != next_entry.modified
                    || prev_entry.attrs != next_entry.attrs =>
            {
                modified.push(next_entry.clone());
            }
            Some(_) => {}
        }
    }
    for (key, prev_entry) in prev {
        if !next.contains_key(key) {
            removed.push(prev_entry.name.clone());
        }
    }

    if added.is_empty() && modified.is_empty() && removed.is_empty() {
        None
    } else {
        Some(DirChangeEvent {
            path: display_path.to_owned(),
            added,
            removed,
            modified,
        })
    }
}

pub(super) fn collect_records(
    buf: &[u8],
    bytes: usize,
    pending: &mut HashMap<String, PendingKind>,
) {
    const NAME_FIELD_OFFSET: usize = std::mem::offset_of!(FILE_NOTIFY_INFORMATION, FileName);
    let limit = bytes.min(buf.len());
    let mut offset = 0usize;
    while offset + size_of::<FILE_NOTIFY_INFORMATION>() <= limit {
        // SAFETY: Bounds checked above; `read_unaligned` handles arbitrary record alignment.
        let info: FILE_NOTIFY_INFORMATION = unsafe {
            let entry_ptr = buf.as_ptr().add(offset).cast::<FILE_NOTIFY_INFORMATION>();
            read_unaligned(entry_ptr)
        };
        let name_bytes = info.FileNameLength as usize;
        let name_start = offset + NAME_FIELD_OFFSET;
        let name_end = (name_start + name_bytes).min(limit);
        let wchar_len = (name_end.saturating_sub(name_start)) / size_of::<u16>();
        let name = if wchar_len > 0 {
            // SAFETY: `name_start..name_end` lies within `buf[..limit]` and `FILE_NOTIFY_INFORMATION` aligns `FileName` to 2 bytes.
            let raw_slice = unsafe {
                let ptr = buf.as_ptr().add(name_start).cast::<u16>();
                slice::from_raw_parts(ptr, wchar_len)
            };
            decode_wide_cstr(raw_slice)
        } else {
            String::new()
        };
        if !name.is_empty() && !name.contains(['\\', '/']) {
            let kind = match info.Action {
                a if a == FILE_ACTION_ADDED || a == FILE_ACTION_RENAMED_NEW_NAME => {
                    PendingKind::Added
                }
                a if a == FILE_ACTION_REMOVED || a == FILE_ACTION_RENAMED_OLD_NAME => {
                    PendingKind::Removed
                }
                a if a == FILE_ACTION_MODIFIED => PendingKind::Modified,
                _ => PendingKind::Modified,
            };
            pending
                .entry(name)
                .and_modify(|prev| {
                    *prev = match (*prev, kind) {
                        (_, PendingKind::Removed) => PendingKind::Removed,
                        (PendingKind::Removed, PendingKind::Added) => PendingKind::Added,
                        (PendingKind::Added, PendingKind::Modified) => PendingKind::Added,
                        _ => kind,
                    };
                })
                .or_insert(kind);
        }
        if info.NextEntryOffset == 0 {
            break;
        }
        offset = offset.saturating_add(info.NextEntryOffset as usize);
    }
}

pub(super) fn apply_diff_to_known(known: &mut HashMap<String, FileEntry>, ev: &DirChangeEvent) {
    for name in &ev.removed {
        known.remove(&name.to_lowercase());
    }
    for entry in ev.added.iter().chain(ev.modified.iter()) {
        known.insert(entry.name.to_lowercase(), entry.clone());
    }
}

/// Collects directory and entry full paths affected by a `DirChangeEvent` for cache invalidation.
pub fn collect_changed_paths(ev: &DirChangeEvent) -> Vec<String> {
    let mut paths = Vec::with_capacity(ev.added.len() + ev.modified.len() + ev.removed.len() + 1);
    let dir = ev.path.trim_end_matches('\\');
    paths.push(ev.path.clone());
    for entry in ev.added.iter().chain(ev.modified.iter()) {
        paths.push(format!("{dir}\\{}", entry.name));
    }
    for name in &ev.removed {
        paths.push(format!("{dir}\\{name}"));
    }
    paths
}

pub(super) fn flush_pending<F>(
    pending: &mut HashMap<String, PendingKind>,
    known: &mut HashMap<String, FileEntry>,
    extended_dir: &str,
    display_path: &str,
    on_change: &F,
) where
    F: Fn(DirChangeEvent),
{
    if pending.is_empty() {
        return;
    }
    let mut added: Vec<FileEntry> = Vec::new();
    let mut removed: Vec<String> = Vec::new();
    let mut modified: Vec<FileEntry> = Vec::new();
    for (name, kind) in pending.drain() {
        match (kind, stat_entry(extended_dir, &name)) {
            (PendingKind::Added, Some(entry)) => added.push(entry),
            (_, Some(entry)) => modified.push(entry),
            (_, None) => removed.push(name),
        }
    }
    if !added.is_empty() || !removed.is_empty() || !modified.is_empty() {
        crate::perf_log::log_event(
            "watch_flush",
            &format!(
                "path={display_path} added={} modified={} removed={}",
                added.len(),
                modified.len(),
                removed.len()
            ),
        );
        let ev = DirChangeEvent {
            path: display_path.to_owned(),
            added,
            removed,
            modified,
        };
        apply_diff_to_known(known, &ev);
        on_change(ev);
    }
}

/// Re-enumerates `extended_dir` after a Win32 buffer overflow and emits any net changes.
pub(super) fn resync_directory<F>(
    extended_dir: &str,
    display_path: &str,
    known: &mut HashMap<String, FileEntry>,
    on_change: &F,
) where
    F: Fn(DirChangeEvent),
{
    let span = crate::perf_log::PerfSpan::start("watch_resync");
    if let Ok(fresh) = snapshot_dir_entries(extended_dir) {
        let count = fresh.len();
        let diff = diff_dir_snapshots(known, &fresh, display_path);
        let (a, m, r) = diff.as_ref().map_or((0, 0, 0), |ev| {
            (ev.added.len(), ev.modified.len(), ev.removed.len())
        });
        if let Some(ev) = diff {
            on_change(ev);
        }
        *known = fresh;
        span.finish(&format!(
            "path={display_path} entries={count} added={a} modified={m} removed={r}"
        ));
    } else {
        span.finish(&format!("path={display_path} ok=false"));
    }
}
