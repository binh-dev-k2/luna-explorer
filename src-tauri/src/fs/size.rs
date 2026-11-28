use crate::error::AppError;
use crate::fs::list::{normalize_extended_path, to_wide_z};
use crate::fs::size_cache::{canonical_cache_key, join_extended, DirSizeCache};
use crate::fs::size_sync::{
    collect_immediate_state, finish_if_no_pending, scan_layer1_sync, stream_pending_subtrees,
    ScanCtx,
};
use crate::model::{CancelToken, DirSizeBatch, SizeSource};
use crate::search::usn::{MftManager, MftQueryResult};
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::ipc::Channel;
use windows::core::PCWSTR;
use windows::Win32::Foundation::GetLastError;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceW, GetFileAttributesW, FILE_ATTRIBUTE_DIRECTORY, INVALID_FILE_ATTRIBUTES,
};

const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS_BIT: u32 = 0x0040_0000;
const DEFAULT_CLUSTER_SIZE: u64 = 4096;
const MIN_CLUSTER_SIZE: u64 = 512;

/// Aligns a logical file size to the volume cluster size, returning `0` for cloud placeholders.
pub fn align_to_cluster(size: u64, cluster_size: u64, attrs: u32) -> u64 {
    if size == 0 || (attrs & FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS_BIT) != 0 {
        return 0;
    }
    let c = cluster_size.max(MIN_CLUSTER_SIZE);
    size.div_ceil(c).saturating_mul(c)
}

fn extract_volume_root(path: &str) -> Option<String> {
    let norm = normalize_extended_path(path).ok()?;
    if let Some(unc) = norm.strip_prefix(r"\\?\UNC\") {
        let mut p = unc.split('\\').filter(|s| !s.is_empty());
        return Some(format!(r"\\{}\{}\", p.next()?, p.next()?));
    }
    let b = norm.strip_prefix(r"\\?\")?.as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        .then(|| format!("{}:\\", b[0] as char))
}

/// Queries the volume cluster size in bytes for `path`, falling back to `4096`.
pub fn volume_cluster_size(path: &str) -> u64 {
    let Some(root) = extract_volume_root(path) else {
        return DEFAULT_CLUSTER_SIZE;
    };
    let (wide, mut spc, mut bps) = (to_wide_z(&root), 0u32, 0u32);
    // SAFETY: `wide` is NUL-terminated UTF-16 and `spc`/`bps` point to initialized stack `u32`s.
    let ok = unsafe {
        GetDiskFreeSpaceW(
            PCWSTR(wide.as_ptr()),
            Some(&raw mut spc),
            Some(&raw mut bps),
            None,
            None,
        )
    };
    let cluster = if ok.is_ok() {
        u64::from(spc).saturating_mul(u64::from(bps))
    } else {
        0
    };
    if cluster > 0 {
        cluster
    } else {
        DEFAULT_CLUSTER_SIZE
    }
}

pub(super) fn lock_cache(cache: &Mutex<DirSizeCache>) -> MutexGuard<'_, DirSizeCache> {
    cache.lock().unwrap_or_else(|p| p.into_inner())
}

pub(super) fn validate_root_dir(extended_dir: &str, display_path: &str) -> Result<(), AppError> {
    let wide = to_wide_z(extended_dir);
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 path string.
    let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    if attrs == INVALID_FILE_ATTRIBUTES {
        // SAFETY: Called immediately after `GetFileAttributesW` returned `INVALID_FILE_ATTRIBUTES`.
        let code = unsafe { GetLastError().0 };
        return Err(AppError::from_win32_code(code, display_path));
    }
    if (attrs & FILE_ATTRIBUTE_DIRECTORY.0) == 0 {
        return Err(AppError::NotADirectory(display_path.to_owned()));
    }
    Ok(())
}

/// Shared coordinator combining `$MFT` fast-path, RAM directory cache, and throttled scan gate.
#[derive(Default)]
pub struct SizeEngine {
    mft: Arc<MftManager>,
    cache: Arc<Mutex<DirSizeCache>>,
    scan_gate: Arc<tokio::sync::Mutex<()>>,
}

impl SizeEngine {
    /// Creates a new `SizeEngine` with default MFT manager and 250k-entry RAM cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a `SizeEngine` sharing an existing `MftManager` instance across subsystems.
    pub fn with_mft(mft: Arc<MftManager>) -> Self {
        Self {
            mft,
            cache: Arc::new(Mutex::new(DirSizeCache::default())),
            scan_gate: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// Returns the number of directory entries currently stored in RAM cache.
    pub fn cache_len(&self) -> usize {
        lock_cache(&self.cache).len()
    }

    /// Invalidates cached metrics and notifies `$MFT` state after filesystem mutations.
    pub fn invalidate_paths(&self, sources: &[String], dest: Option<&str>) {
        let mut norm: Vec<String> = sources
            .iter()
            .filter_map(|s| normalize_extended_path(s).ok())
            .collect();
        if let Some(d) = dest {
            let res = if d.contains(['\\', '/', ':']) {
                normalize_extended_path(d).ok()
            } else {
                norm.first()
                    .and_then(|s| s.rsplit_once('\\').map(|(p, _)| join_extended(p, d)))
            };
            if let Some(ext) = res {
                norm.push(ext);
            }
        }
        if norm.is_empty() {
            return;
        }
        {
            let mut c = lock_cache(&self.cache);
            for p in &norm {
                c.invalidate_path(p);
            }
        }
        self.mft.notify_paths_changed(&norm);
    }

    /// Synchronously executes Layer 1 (cache + background scan) for integration testing.
    pub fn scan_with_cache_sync<F>(
        &self,
        path: &str,
        request_id: u64,
        cancel: &CancelToken,
        on_batch: F,
    ) -> Result<(), AppError>
    where
        F: FnMut(DirSizeBatch) -> Result<(), AppError>,
    {
        scan_layer1_sync(path, request_id, cancel, Some(&self.cache), on_batch)
    }
}

/// Synchronously computes immediate and parallel recursive TreeSize metrics for `path`.
pub fn scan_dir_sizes_sync<F>(
    path: &str,
    request_id: u64,
    cancel: &CancelToken,
    on_batch: F,
) -> Result<(), AppError>
where
    F: FnMut(DirSizeBatch) -> Result<(), AppError>,
{
    scan_layer1_sync(path, request_id, cancel, None, on_batch)
}

fn send_ipc(channel: &Channel<DirSizeBatch>, batch: DirSizeBatch) -> Result<(), AppError> {
    channel
        .send(batch)
        .map_err(|e| AppError::Channel(e.to_string()))
}

/// Streams TreeSize batches via `$MFT`, RAM cache, or throttled background scan.
pub async fn dir_size(
    path: String,
    request_id: u64,
    channel: Channel<DirSizeBatch>,
    cancel: CancelToken,
    engine: &SizeEngine,
) -> Result<(), AppError> {
    let span = crate::perf_log::PerfSpan::start("dir_size_job");
    let ext = normalize_extended_path(&path)?;
    let key = canonical_cache_key(&ext);
    let force = lock_cache(&engine.cache).check_manual_rescan(&key);
    let (mft, mft_dir, mft_cancel) = (Arc::clone(&engine.mft), ext.clone(), cancel.clone());
    match tokio::task::spawn_blocking(move || mft.query_or_start(&mft_dir, &mft_cancel, force))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
    {
        MftQueryResult::Hit(m) => {
            span.finish(&format!(
                "path={path} source=mft force={force} files={} folders={} size_bytes={} pending_dirs=0",
                m.total_files, m.total_folders, m.total_size
            ));
            return send_ipc(
                &channel,
                DirSizeBatch {
                    request_id,
                    items: m.items,
                    total_size: m.total_size,
                    total_allocated: m.total_allocated,
                    total_files: m.total_files,
                    total_folders: m.total_folders,
                    done: true,
                    source: SizeSource::Mft,
                },
            );
        }
        MftQueryResult::Cancelled => {
            span.finish(&format!(
                "path={path} source=cancelled force={force} stage=mft"
            ));
            return Ok(());
        }
        MftQueryResult::Fallback => {}
    }
    dir_size_fallback(
        FallbackReq {
            path,
            ext,
            key,
            force,
            request_id,
        },
        channel,
        cancel,
        engine,
        span,
    )
    .await
}

struct FallbackReq {
    path: String,
    ext: String,
    key: String,
    force: bool,
    request_id: u64,
}

async fn dir_size_fallback(
    req: FallbackReq,
    channel: Channel<DirSizeBatch>,
    cancel: CancelToken,
    engine: &SizeEngine,
    span: crate::perf_log::PerfSpan,
) -> Result<(), AppError> {
    let FallbackReq {
        path,
        ext,
        key,
        force,
        request_id,
    } = req;
    let log_path = path.clone();
    let (imm_dir, imm_cancel, imm_cache) = (ext, cancel.clone(), Arc::clone(&engine.cache));
    let (cluster, mut st) = tokio::task::spawn_blocking(move || {
        let cs = volume_cluster_size(&imm_dir);
        let state = collect_immediate_state(&imm_dir, &path, cs, &imm_cancel, Some(&imm_cache))?;
        Ok::<_, AppError>((cs, state))
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))??;
    if cancel.is_cancelled() {
        span.finish(&format!(
            "path={log_path} source=cancelled force={force} stage=immediate"
        ));
        return Ok(());
    }
    let pending_cnt = st.pending_dirs.len();
    if let Some(res) =
        finish_if_no_pending(&mut st, &key, request_id, Some(&engine.cache), &mut |b| {
            send_ipc(&channel, b)
        })
    {
        span.finish(&format!(
            "path={log_path} source={} force={force} files={} folders={} size_bytes={} pending_dirs=0",
            if st.used_cache { "cache" } else { "scan_imm" },
            st.totals.files,
            st.totals.folders,
            st.totals.size
        ));
        return res;
    }
    let immediate = std::mem::take(&mut st.items);
    send_ipc(
        &channel,
        st.batch(request_id, immediate, false, SizeSource::Scan),
    )?;
    let _gate = engine.scan_gate.lock().await;
    if cancel.is_cancelled() {
        span.finish(&format!(
            "path={log_path} source=cancelled force={force} stage=gate"
        ));
        return Ok(());
    }
    let bg_cache = Arc::clone(&engine.cache);
    let (res, totals, was_cancelled) = tokio::task::spawn_blocking(move || {
        let ctx = ScanCtx {
            root_key: Some(&key),
            req: request_id,
            cluster,
            cancel: &cancel,
            cache: Some(&bg_cache),
            emit_progress: true,
        };
        let r = stream_pending_subtrees(&mut st, &ctx, &mut |b| send_ipc(&channel, b));
        (r, st.totals, cancel.is_cancelled())
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))?;
    span.finish(&format!(
        "path={log_path} source={} force={force} files={} folders={} size_bytes={} pending_dirs={pending_cnt}",
        if was_cancelled { "cancelled" } else { "scan" },
        totals.files,
        totals.folders,
        totals.size
    ));
    res
}
