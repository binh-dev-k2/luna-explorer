use crate::error::AppError;
use crate::fs::list::normalize_extended_path;
use crate::fs::size::{lock_cache, validate_root_dir, volume_cluster_size};
use crate::fs::size_cache::{canonical_cache_key, join_extended, CachedDirMetrics, DirSizeCache};
use crate::fs::size_scan::{
    background_pool, compute_file_allocated, enum_dir_full_info, make_dir_item, open_dir_handle,
    scan_subtree_with_frames, SubtreeEvent,
};
use crate::model::{CancelToken, DirSizeBatch, DirSizeItem, SizeSource};
use crossbeam_channel::{Receiver, RecvTimeoutError};
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT};

const THROTTLE_MS: u64 = 150;
const THROTTLE_MAX_ITEMS: usize = 64;
const RECV_POLL_MS: u64 = 50;

fn metrics_of(item: &DirSizeItem) -> CachedDirMetrics {
    CachedDirMetrics {
        size: item.size,
        allocated: item.allocated,
        files: item.files,
        folders: item.folders,
    }
}

#[derive(Default)]
pub(super) struct ImmediateState {
    pub(super) items: Vec<DirSizeItem>,
    pub(super) pending_dirs: Vec<(String, String)>,
    pub(super) totals: CachedDirMetrics,
    pub(super) used_cache: bool,
}

impl ImmediateState {
    pub(super) fn batch_with(
        &self,
        req: u64,
        items: Vec<DirSizeItem>,
        totals: CachedDirMetrics,
        done: bool,
        source: SizeSource,
    ) -> DirSizeBatch {
        DirSizeBatch {
            request_id: req,
            items,
            total_size: totals.size,
            total_allocated: totals.allocated,
            total_files: totals.files,
            total_folders: totals.folders,
            done,
            source,
        }
    }

    pub(super) fn batch(
        &self,
        req: u64,
        items: Vec<DirSizeItem>,
        done: bool,
        source: SizeSource,
    ) -> DirSizeBatch {
        self.batch_with(req, items, self.totals, done, source)
    }
}

pub(super) fn collect_immediate_state(
    ext: &str,
    display: &str,
    cluster: u64,
    cancel: &CancelToken,
    cache: Option<&Mutex<DirSizeCache>>,
) -> Result<ImmediateState, AppError> {
    validate_root_dir(ext, display)?;
    let handle = open_dir_handle(ext).map_err(|c| AppError::from_win32_code(c, display))?;
    let (mut st, mut subdirs, mut buf) = (ImmediateState::default(), Vec::new(), vec![0u64; 8192]);
    enum_dir_full_info(&handle, &mut buf, cancel, |entry| {
        let name = String::from_utf16_lossy(entry.name_utf16);
        if (entry.attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
            st.totals.folders = st.totals.folders.saturating_add(1);
            if (entry.attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) == 0 {
                subdirs.push(name);
            } else {
                st.items
                    .push(make_dir_item(name, CachedDirMetrics::default(), false));
            }
            return;
        }
        let m = CachedDirMetrics {
            size: entry.size,
            allocated: compute_file_allocated(entry.size, entry.allocated, cluster, entry.attrs),
            files: 1,
            folders: 0,
        };
        st.totals.add(m);
        st.items.push(make_dir_item(name, m, false));
    })
    .map_err(|c| AppError::from_win32_code(c, display))?;
    if !cancel.is_cancelled() {
        let guard = cache.map(lock_cache);
        for name in subdirs {
            let child = join_extended(ext, &name);
            if let Some(m) = guard.as_ref().and_then(|c| c.get(&child)) {
                st.used_cache = true;
                st.totals.add(m);
                st.items.push(make_dir_item(name, m, false));
            } else {
                st.pending_dirs.push((name.clone(), child));
                st.items
                    .push(make_dir_item(name, CachedDirMetrics::default(), true));
            }
        }
    }
    Ok(st)
}

fn live_totals(
    base: CachedDirMetrics,
    in_progress: &HashMap<String, CachedDirMetrics>,
) -> CachedDirMetrics {
    in_progress.values().copied().fold(base, |mut acc, m| {
        acc.add(m);
        acc
    })
}

fn flush_size_buf<F: FnMut(DirSizeBatch) -> Result<(), AppError>>(
    st: &ImmediateState,
    buf: &mut HashMap<String, DirSizeItem>,
    live: &HashMap<String, CachedDirMetrics>,
    req: u64,
    cancel: &CancelToken,
    on_batch: &mut F,
) -> Result<(), AppError> {
    if buf.is_empty() {
        return Ok(());
    }
    let items: Vec<DirSizeItem> = std::mem::take(buf).into_values().collect();
    on_batch(st.batch_with(
        req,
        items,
        live_totals(st.totals, live),
        false,
        SizeSource::Scan,
    ))
    .inspect_err(|_| cancel.cancel())
}

fn drain_throttled_rx<F: FnMut(DirSizeBatch) -> Result<(), AppError>>(
    rx: &Receiver<SubtreeEvent>,
    st: &mut ImmediateState,
    rk: Option<&str>,
    req: u64,
    cancel: &CancelToken,
    cache: Option<&Mutex<DirSizeCache>>,
    on_batch: &mut F,
) -> Result<(), AppError> {
    let mut buf: HashMap<String, DirSizeItem> = HashMap::new();
    let mut in_progress: HashMap<String, CachedDirMetrics> = HashMap::new();
    let mut last_flush = Instant::now();
    while !cancel.is_cancelled() {
        match rx.recv_timeout(Duration::from_millis(RECV_POLL_MS)) {
            Ok(SubtreeEvent::Progress(item)) => {
                in_progress.insert(item.name.clone(), metrics_of(&item));
                buf.insert(item.name.clone(), item);
            }
            Ok(SubtreeEvent::Done(item, frames)) => {
                if cancel.is_cancelled() {
                    return Ok(());
                }
                in_progress.remove(&item.name);
                st.totals.add(metrics_of(&item));
                if let Some(c) = cache {
                    let n = frames.len();
                    let mut guard = lock_cache(c);
                    guard.insert_many(frames);
                    crate::perf_log::log_event(
                        "size_cache_insert",
                        &format!("inserted={n} total_entries={} disk_bytes=0", guard.len()),
                    );
                }
                buf.insert(item.name.clone(), item);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if !buf.is_empty()
            && (buf.len() >= THROTTLE_MAX_ITEMS
                || last_flush.elapsed() >= Duration::from_millis(THROTTLE_MS))
        {
            flush_size_buf(st, &mut buf, &in_progress, req, cancel, on_batch)?;
            last_flush = Instant::now();
        }
    }
    if cancel.is_cancelled() {
        return Ok(());
    }
    flush_size_buf(st, &mut buf, &in_progress, req, cancel, on_batch)?;
    if let (Some(c), Some(k)) = (cache, rk) {
        let mut guard = lock_cache(c);
        guard.insert_many([(k.to_owned(), st.totals)]);
        crate::perf_log::log_event(
            "size_cache_insert",
            &format!("inserted=1 total_entries={} disk_bytes=0", guard.len()),
        );
    }
    on_batch(st.batch(req, Vec::new(), true, SizeSource::Scan))
}

pub(super) struct ScanCtx<'a> {
    pub(super) root_key: Option<&'a str>,
    pub(super) req: u64,
    pub(super) cluster: u64,
    pub(super) cancel: &'a CancelToken,
    pub(super) cache: Option<&'a Mutex<DirSizeCache>>,
    pub(super) emit_progress: bool,
}

pub(super) fn stream_pending_subtrees<F: FnMut(DirSizeBatch) -> Result<(), AppError>>(
    st: &mut ImmediateState,
    ctx: &ScanCtx<'_>,
    on_batch: &mut F,
) -> Result<(), AppError> {
    let pending = std::mem::take(&mut st.pending_dirs);
    std::thread::scope(|s| -> Result<(), AppError> {
        let (tx, rx) = crossbeam_channel::unbounded();
        s.spawn(move || {
            background_pool().install(|| {
                pending.par_iter().for_each(|(name, child)| {
                    if !ctx.cancel.is_cancelled() {
                        let prog = ctx.emit_progress.then_some(&tx);
                        if let Some((item, frames)) =
                            scan_subtree_with_frames(name, child, ctx.cluster, ctx.cancel, prog)
                        {
                            let _ = tx.send(SubtreeEvent::Done(item, frames));
                        }
                    }
                })
            })
        });
        drain_throttled_rx(
            &rx,
            st,
            ctx.root_key,
            ctx.req,
            ctx.cancel,
            ctx.cache,
            on_batch,
        )
    })
}

pub(super) fn finish_if_no_pending<F: FnMut(DirSizeBatch) -> Result<(), AppError>>(
    st: &mut ImmediateState,
    key: &str,
    req: u64,
    cache: Option<&Mutex<DirSizeCache>>,
    on_batch: &mut F,
) -> Option<Result<(), AppError>> {
    if !st.pending_dirs.is_empty() {
        return None;
    }
    let root_was_cached = cache.is_some_and(|c| {
        let mut guard = lock_cache(c);
        let existed = guard.get(key).is_some();
        guard.insert_many([(key.to_owned(), st.totals)]);
        crate::perf_log::log_event(
            "size_cache_insert",
            &format!("inserted=1 total_entries={} disk_bytes=0", guard.len()),
        );
        existed
    });
    let src = if st.used_cache || root_was_cached {
        SizeSource::Cache
    } else {
        SizeSource::Scan
    };
    let items = std::mem::take(&mut st.items);
    Some(on_batch(st.batch(req, items, true, src)))
}

pub(super) fn scan_layer1_sync<F: FnMut(DirSizeBatch) -> Result<(), AppError>>(
    path: &str,
    req: u64,
    cancel: &CancelToken,
    cache: Option<&Mutex<DirSizeCache>>,
    mut on_batch: F,
) -> Result<(), AppError> {
    let ext = normalize_extended_path(path)?;
    let (key, cluster) = (canonical_cache_key(&ext), volume_cluster_size(&ext));
    let mut st = collect_immediate_state(&ext, path, cluster, cancel, cache)?;
    if cancel.is_cancelled() {
        return Ok(());
    }
    if let Some(res) = finish_if_no_pending(&mut st, &key, req, cache, &mut on_batch) {
        return res;
    }
    let immediate = std::mem::take(&mut st.items);
    on_batch(st.batch(req, immediate, false, SizeSource::Scan))?;
    if cancel.is_cancelled() {
        return Ok(());
    }
    let ctx = ScanCtx {
        root_key: Some(&key),
        req,
        cluster,
        cancel,
        cache,
        emit_progress: false,
    };
    stream_pending_subtrees(&mut st, &ctx, &mut on_batch)
}
