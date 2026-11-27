use crate::error::AppError;
use crate::model::CancelToken;
pub use crate::search::index::MftDirMetrics;
use crate::search::index::MftVolumeIndex;
use crate::search::mft::{
    get_ntfs_volume_data, open_volume_read, stream_mft_volume, NtfsVolumeInfo, ParsedMftRecord,
};
use crate::search::usn_io::{
    collect_usn_updates, lower_thread_priority, query_usn_journal, UsnSyncState,
};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock, RwLockWriteGuard};
use std::time::Duration;

/// Outcome of querying or starting the NTFS `$MFT` index for a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MftQueryResult {
    Hit(MftDirMetrics),
    Cancelled,
    Fallback,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum DriveStatus {
    #[default]
    Uninitialized,
    Building,
    Ready,
    Unavailable,
}

#[derive(Default)]
struct DriveSlot {
    status: Mutex<DriveStatus>,
    cv: Condvar,
    index: RwLock<Option<MftVolumeIndex>>,
    sync_state: Mutex<Option<UsnSyncState>>,
    shutdown: AtomicBool,
    build_cancel: CancelToken,
}

fn lock_m<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn write_rw<T>(rw: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    rw.write().unwrap_or_else(|p| p.into_inner())
}

fn parse_drive(path: &str, require_extended: bool) -> Option<char> {
    if path.starts_with(r"\\?\UNC\") || (path.starts_with(r"\\") && !path.starts_with(r"\\?\")) {
        return None;
    }
    let body = if require_extended {
        path.strip_prefix(r"\\?\")?
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path)
    };
    let b = body.as_bytes();
    let min_len = if require_extended { 3 } else { 2 };
    let slash_ok = !require_extended || b.get(2) == Some(&b'\\');
    (b.len() >= min_len && b[0].is_ascii_alphabetic() && b[1] == b':' && slash_ok)
        .then(|| (b[0] as char).to_ascii_uppercase())
}

fn drain_usn_with_sync(slot: &DriveSlot, sync: &mut UsnSyncState) -> bool {
    match collect_usn_updates(sync) {
        Ok(updates) if !updates.is_empty() => {
            if let Some(ref mut idx) = *write_rw(&slot.index) {
                idx.apply_batch_updates(updates);
            }
            true
        }
        Ok(_) | Err(true) => true,
        Err(false) => false,
    }
}

fn drain_usn_for_slot(slot: &DriveSlot) -> bool {
    let ok = {
        let mut guard = lock_m(&slot.sync_state);
        guard
            .as_mut()
            .is_some_and(|sync| drain_usn_with_sync(slot, sync))
    };
    if !ok {
        *lock_m(&slot.status) = DriveStatus::Unavailable;
        slot.cv.notify_all();
    }
    ok
}

fn run_drive_worker(slot: Arc<DriveSlot>, drive: char, info: NtfsVolumeInfo) {
    lower_thread_priority();
    let built_ok = {
        let mut guard = lock_m(&slot.sync_state);
        let Some(sync) = guard.as_mut() else { return };
        let (tx, rx) = crossbeam_channel::bounded::<ParsedMftRecord>(4096);
        let res = std::thread::scope(|s| {
            let builder =
                s.spawn(|| MftVolumeIndex::build(drive, info.estimated_records(), rx.into_iter()));
            let stream_res = stream_mft_volume(&sync.vol, &info, &slot.build_cancel, |rec| {
                let _ = tx.send(rec);
            });
            drop(tx);
            let idx = builder.join().ok();
            stream_res.and(idx.ok_or_else(|| AppError::Internal("MFT builder failed".into())))
        });
        match res {
            Ok(idx) if !slot.shutdown.load(Ordering::Acquire) => {
                *write_rw(&slot.index) = Some(idx);
                drain_usn_with_sync(&slot, sync)
            }
            _ => false,
        }
    };
    *lock_m(&slot.status) = if built_ok {
        DriveStatus::Ready
    } else {
        DriveStatus::Unavailable
    };
    slot.cv.notify_all();
    while built_ok && !slot.shutdown.load(Ordering::Acquire) {
        for _ in 0..4 {
            if slot.shutdown.load(Ordering::Acquire) {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        if !drain_usn_for_slot(&slot) {
            break;
        }
    }
}

/// Manages per-volume `$MFT` indexes and realtime USN Journal delta updates.
pub struct MftManager {
    drives: Mutex<HashMap<char, Arc<DriveSlot>>>,
}

impl Default for MftManager {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MftManager {
    fn drop(&mut self) {
        for slot in lock_m(&self.drives).values() {
            slot.shutdown.store(true, Ordering::Release);
            slot.build_cancel.cancel();
        }
    }
}

impl MftManager {
    /// Creates an empty, lazy-probing `MftManager`.
    pub fn new() -> Self {
        Self {
            drives: Mutex::new(HashMap::new()),
        }
    }

    fn start_probe_locked(&self, slot: &Arc<DriveSlot>, drive: char, status: &mut DriveStatus) {
        match open_volume_read(drive).and_then(|v| get_ntfs_volume_data(&v).map(|i| (v, i))) {
            Ok((vol, info)) => {
                let cursor = query_usn_journal(&vol).ok();
                *lock_m(&slot.sync_state) = Some(UsnSyncState {
                    vol,
                    bytes_per_record: info.bytes_per_record,
                    cursor,
                });
                *status = DriveStatus::Building;
                let w_slot = Arc::clone(slot);
                if std::thread::Builder::new()
                    .name(format!("luna-mft-{drive}"))
                    .spawn(move || run_drive_worker(w_slot, drive, info))
                    .is_err()
                {
                    *lock_m(&slot.sync_state) = None;
                    *status = DriveStatus::Unavailable;
                    slot.cv.notify_all();
                }
            }
            Err(_) => {
                *status = DriveStatus::Unavailable;
                slot.cv.notify_all();
            }
        }
    }

    fn ensure_ready(
        &self,
        slot: &Arc<DriveSlot>,
        drive: char,
        cancel: &CancelToken,
    ) -> DriveStatus {
        let mut guard = lock_m(&slot.status);
        if *guard == DriveStatus::Uninitialized {
            self.start_probe_locked(slot, drive, &mut guard);
        }
        while *guard == DriveStatus::Building {
            if cancel.is_cancelled() {
                return DriveStatus::Building;
            }
            guard = slot
                .cv
                .wait_timeout(guard, Duration::from_millis(50))
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
        *guard
    }

    /// Queries cached `$MFT` metrics for `extended_dir`, probing/building lazily on first use.
    pub fn query_or_start(
        &self,
        extended_dir: &str,
        cancel: &CancelToken,
        force_sync: bool,
    ) -> MftQueryResult {
        if cancel.is_cancelled() {
            return MftQueryResult::Cancelled;
        }
        let Some(drive) = parse_drive(extended_dir, true) else {
            return MftQueryResult::Fallback;
        };
        let slot = Arc::clone(
            lock_m(&self.drives)
                .entry(drive)
                .or_insert_with(|| Arc::new(DriveSlot::default())),
        );
        match self.ensure_ready(&slot, drive, cancel) {
            DriveStatus::Ready => {
                if cancel.is_cancelled() {
                    return MftQueryResult::Cancelled;
                }
                if force_sync && !drain_usn_for_slot(&slot) {
                    return MftQueryResult::Fallback;
                }
                let guard = slot.index.read().unwrap_or_else(|p| p.into_inner());
                guard
                    .as_ref()
                    .and_then(|idx| idx.query_dir(extended_dir))
                    .map_or(MftQueryResult::Fallback, MftQueryResult::Hit)
            }
            DriveStatus::Building => MftQueryResult::Cancelled,
            DriveStatus::Uninitialized | DriveStatus::Unavailable => MftQueryResult::Fallback,
        }
    }

    /// Runs `query_fn` against a ready `$MFT` volume index for `drive`, returning `None` to trigger fallback.
    pub fn search_volume<T>(
        &self,
        drive: char,
        cancel: &CancelToken,
        query_fn: impl FnOnce(&MftVolumeIndex) -> T,
    ) -> Option<T> {
        if cancel.is_cancelled() {
            return None;
        }
        let drive = drive.to_ascii_uppercase();
        let slot = Arc::clone(
            lock_m(&self.drives)
                .entry(drive)
                .or_insert_with(|| Arc::new(DriveSlot::default())),
        );
        match self.ensure_ready(&slot, drive, cancel) {
            DriveStatus::Ready if !cancel.is_cancelled() => {
                let guard = slot.index.read().unwrap_or_else(|p| p.into_inner());
                guard.as_ref().map(query_fn)
            }
            _ => None,
        }
    }

    /// Immediately drains pending USN changes for every drive referenced by `paths`.
    pub fn notify_paths_changed(&self, paths: &[String]) {
        let drives: HashSet<char> = paths.iter().filter_map(|p| parse_drive(p, false)).collect();
        if drives.is_empty() {
            return;
        }
        let slots: Vec<Arc<DriveSlot>> = {
            let guard = lock_m(&self.drives);
            drives
                .into_iter()
                .filter_map(|d| guard.get(&d).cloned())
                .collect()
        };
        for slot in slots {
            if *lock_m(&slot.status) == DriveStatus::Ready {
                let _ = drain_usn_for_slot(&slot);
            }
        }
    }
}
