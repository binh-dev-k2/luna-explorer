use crate::fs::list::to_wide_z;
use crate::fs::size::align_to_cluster;
use crate::fs::size_cache::{canonical_cache_key, join_extended, CachedDirMetrics};
use crate::model::{CancelToken, DirSizeItem};
use crossbeam_channel::Sender;
use std::mem::{align_of, offset_of, size_of};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::{Error as WinError, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_NO_MORE_FILES, HANDLE, WIN32_ERROR};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FileFullDirectoryInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_COMPRESSED,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SPARSE_FILE,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_SEQUENTIAL_SCAN, FILE_FULL_DIR_INFO, FILE_LIST_DIRECTORY,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS_BIT: u32 = 0x0040_0000;
const ENUM_BUF_U64_LEN: usize = 8192;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
static BG_POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();

/// Events streamed from a worker scanning one top-level subdirectory.
pub(crate) enum SubtreeEvent {
    Progress(DirSizeItem),
    Done(DirSizeItem, Vec<(String, CachedDirMetrics)>),
}

/// Returns the dedicated low-priority background Rayon pool for directory sizing.
pub(crate) fn background_pool() -> &'static rayon::ThreadPool {
    BG_POOL.get_or_init(|| {
        let cpus = std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(4);
        let build = |n| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(n)
                .thread_name(|i| format!("luna-size-bg-{i}"))
                .start_handler(|_| {
                    // SAFETY: `GetCurrentThread` returns a valid pseudo-handle for this worker thread.
                    let t = unsafe { GetCurrentThread() };
                    // SAFETY: Below-normal thread scheduling prevents UI starvation without disk stalls.
                    let _ = unsafe { SetThreadPriority(t, THREAD_PRIORITY_BELOW_NORMAL) };
                })
                .build()
        };
        build((cpus / 2).clamp(2, 4))
            .or_else(|_| build(1))
            .unwrap_or_else(|err| panic!("background size thread pool init failed: {err}"))
    })
}

/// RAII wrapper around an open Win32 directory `HANDLE`.
pub(crate) struct OwnedDirHandle(HANDLE);
impl Drop for OwnedDirHandle {
    fn drop(&mut self) {
        // SAFETY: `self.0` was opened by `CreateFileW` and has not been closed yet.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn win32_code(err: &WinError) -> u32 {
    WIN32_ERROR::from_error(err).map_or(err.code().0 as u32, |w| w.0)
}

/// Opens a directory handle with backup semantics and sequential scan hint.
pub(crate) fn open_dir_handle(extended_dir: &str) -> Result<OwnedDirHandle, u32> {
    let wide = to_wide_z(extended_dir);
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_SEQUENTIAL_SCAN;
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 directory path.
    let res = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            share,
            None,
            OPEN_EXISTING,
            flags,
            None,
        )
    };
    res.map(OwnedDirHandle).map_err(|err| win32_code(&err))
}

/// Borrowed view of one entry returned by `GetFileInformationByHandleEx(FileFullDirectoryInfo)`.
pub(crate) struct RawDirEntry<'a> {
    pub name_utf16: &'a [u16],
    pub attrs: u32,
    pub size: u64,
    pub allocated: u64,
}

fn parse_entry_at(buf_bytes: &[u8], offset: usize) -> Option<(RawDirEntry<'_>, u32)> {
    if offset.checked_add(size_of::<FILE_FULL_DIR_INFO>())? > buf_bytes.len() {
        return None;
    }
    // SAFETY: Bounds `[offset .. offset + size_of::<FILE_FULL_DIR_INFO>()]` verified above.
    let info = unsafe {
        buf_bytes
            .as_ptr()
            .add(offset)
            .cast::<FILE_FULL_DIR_INFO>()
            .read_unaligned()
    };
    let name_start = offset.checked_add(offset_of!(FILE_FULL_DIR_INFO, FileName))?;
    let name_bytes = info.FileNameLength as usize;
    if name_start.checked_add(name_bytes)? > buf_bytes.len() {
        return None;
    }
    let name_ptr = buf_bytes.as_ptr().wrapping_add(name_start);
    if !(name_ptr as usize).is_multiple_of(align_of::<u16>()) {
        return None;
    }
    // SAFETY: `name_ptr` is `u16`-aligned and `[name_start .. name_start + name_bytes]` is in bounds.
    let name_utf16 = unsafe { std::slice::from_raw_parts(name_ptr.cast::<u16>(), name_bytes / 2) };
    let entry = RawDirEntry {
        name_utf16,
        attrs: info.FileAttributes,
        size: u64::try_from(info.EndOfFile).unwrap_or(0),
        allocated: u64::try_from(info.AllocationSize).unwrap_or(0),
    };
    Some((entry, info.NextEntryOffset))
}

fn walk_dir_buffer<F: FnMut(RawDirEntry<'_>)>(
    buf: &[u64],
    buf_bytes_len: usize,
    cancel: &CancelToken,
    on_entry: &mut F,
) {
    // SAFETY: `buf` is initialized `[u64]` reinterpreted as `[u8]` of identical byte length.
    let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), buf_bytes_len) };
    let mut offset = 0usize;
    while !cancel.is_cancelled() {
        let Some((entry, next_off)) = parse_entry_at(bytes, offset) else {
            break;
        };
        if !matches!(entry.name_utf16, [0x002E] | [0x002E, 0x002E]) {
            on_entry(entry);
        }
        let Some(next) = (next_off != 0)
            .then(|| offset.checked_add(next_off as usize))
            .flatten()
        else {
            break;
        };
        offset = next;
    }
}

/// Bulk-enumerates directory entries using `GetFileInformationByHandleEx(FileFullDirectoryInfo)`.
pub(crate) fn enum_dir_full_info<F: FnMut(RawDirEntry<'_>)>(
    handle: &OwnedDirHandle,
    buf: &mut [u64],
    cancel: &CancelToken,
    mut on_entry: F,
) -> Result<(), u32> {
    let len = std::mem::size_of_val(buf);
    while !cancel.is_cancelled() {
        let ptr = buf.as_mut_ptr().cast();
        // SAFETY: `handle.0` is valid and `buf` provides `len` writable bytes.
        let res = unsafe {
            GetFileInformationByHandleEx(handle.0, FileFullDirectoryInfo, ptr, len as u32)
        };
        if let Err(err) = res {
            let code = win32_code(&err);
            return (code == ERROR_NO_MORE_FILES.0).then_some(()).ok_or(code);
        }
        walk_dir_buffer(buf, len, cancel, &mut on_entry);
    }
    Ok(())
}

/// Computes exact on-disk allocation for a file, preserving sparse/compressed and cloud rules.
pub(crate) fn compute_file_allocated(eof: u64, raw_alloc: u64, cluster: u64, attrs: u32) -> u64 {
    if eof == 0 || (attrs & FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS_BIT) != 0 {
        return 0;
    }
    if (attrs & (FILE_ATTRIBUTE_COMPRESSED.0 | FILE_ATTRIBUTE_SPARSE_FILE.0)) != 0 {
        return raw_alloc;
    }
    align_to_cluster(eof, cluster, attrs)
}

struct DirFrame {
    parent_idx: Option<usize>,
    path: String,
    key: String,
    metrics: CachedDirMetrics,
    readable: bool,
}

impl DirFrame {
    fn new(parent_idx: Option<usize>, path: String) -> Self {
        let key = canonical_cache_key(&path);
        Self {
            parent_idx,
            path,
            key,
            metrics: CachedDirMetrics::default(),
            readable: false,
        }
    }
}

pub(crate) fn make_dir_item(name: String, m: CachedDirMetrics, scanning: bool) -> DirSizeItem {
    DirSizeItem {
        name,
        size: m.size,
        allocated: m.allocated,
        files: m.files,
        folders: m.folders,
        scanning,
    }
}

fn scan_frame_entries(
    fidx: usize,
    dir: &str,
    frames: &mut Vec<DirFrame>,
    live: &mut CachedDirMetrics,
    buf: &mut [u64],
    cs: u64,
    cancel: &CancelToken,
) {
    let Ok(handle) = open_dir_handle(dir) else {
        return;
    };
    frames[fidx].readable = true;
    let _ = enum_dir_full_info(&handle, buf, cancel, |entry| {
        if (entry.attrs & FILE_ATTRIBUTE_DIRECTORY.0) == 0 {
            let alloc = compute_file_allocated(entry.size, entry.allocated, cs, entry.attrs);
            frames[fidx].metrics.add_file(entry.size, alloc);
            live.add_file(entry.size, alloc);
            return;
        }
        frames[fidx].metrics.folders = frames[fidx].metrics.folders.saturating_add(1);
        live.folders = live.folders.saturating_add(1);
        if (entry.attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) == 0 {
            let path = join_extended(dir, &String::from_utf16_lossy(entry.name_utf16));
            frames.push(DirFrame::new(Some(fidx), path));
        }
    });
}

/// Scans `root_dir`, optionally streaming throttled live `Progress` events and returning exact cache frames.
pub(crate) fn scan_subtree_with_frames(
    name: &str,
    root_dir: &str,
    cs: u64,
    cancel: &CancelToken,
    on_progress: Option<&Sender<SubtreeEvent>>,
) -> Option<(DirSizeItem, Vec<(String, CachedDirMetrics)>)> {
    let span = crate::perf_log::PerfSpan::start("dir_size_subtree");
    let mut buf = vec![0u64; ENUM_BUF_U64_LEN];
    let (mut live, mut last_emit) = (CachedDirMetrics::default(), Instant::now());
    let mut frames = vec![DirFrame::new(None, root_dir.to_owned())];
    let mut idx = 0usize;
    while idx < frames.len() {
        if cancel.is_cancelled() {
            span.finish(&format!(
                "path={root_dir} files={} folders={} cached_frames=0 cancelled=true",
                live.files, live.folders
            ));
            return None;
        }
        let dir = frames[idx].path.clone();
        scan_frame_entries(idx, &dir, &mut frames, &mut live, &mut buf, cs, cancel);
        if let Some(tx) = on_progress {
            if last_emit.elapsed() >= PROGRESS_INTERVAL && !cancel.is_cancelled() {
                let _ = tx.send(SubtreeEvent::Progress(make_dir_item(
                    name.to_owned(),
                    live,
                    true,
                )));
                last_emit = Instant::now();
            }
        }
        idx += 1;
    }
    if cancel.is_cancelled() {
        span.finish(&format!(
            "path={root_dir} files={} folders={} cached_frames=0 cancelled=true",
            live.files, live.folders
        ));
        return None;
    }
    for i in (1..frames.len()).rev() {
        let child = frames[i].metrics;
        if let Some(p) = frames[i].parent_idx {
            frames[p].metrics.add(child);
        }
    }
    let item = make_dir_item(name.to_owned(), frames[0].metrics, false);
    let cached: Vec<(String, CachedDirMetrics)> = frames
        .into_iter()
        .filter(|f| f.readable)
        .map(|f| (f.key, f.metrics))
        .collect();
    span.finish(&format!(
        "path={root_dir} files={} folders={} cached_frames={} cancelled=false",
        item.files,
        item.folders,
        cached.len()
    ));
    Some((item, cached))
}
