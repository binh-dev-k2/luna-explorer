use crate::error::AppError;
use crate::fs::list::{normalize_extended_path, to_wide_z};
use crate::fs::size_cache::canonical_cache_key;
pub use crate::fs::watch_resync::{
    collect_changed_paths, diff_dir_snapshots, should_full_resync, snapshot_dir_entries,
};
use crate::fs::watch_resync::{collect_records, flush_pending, resync_directory, PendingKind};
use crate::model::DirChangeEvent;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_NOTIFY_ENUM_DIR, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{
    CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, INFINITE,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

const DEBOUNCE_MS: u32 = 100;
const MAX_DEBOUNCE_MS: u64 = 250;
const MAX_PENDING_BEFORE_FLUSH: usize = 512;

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            // SAFETY: Handle belongs exclusively to `OwnedHandle` and has not been closed yet.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

struct SendHandle(HANDLE);

// SAFETY: Win32 Event HANDLEs are thread-safe kernel objects and remain valid until dropped by `ActiveWatch`.
unsafe impl Send for SendHandle {}
// SAFETY: `SetEvent` / `CloseHandle` on manual-reset event HANDLEs do not alias unsynchronized memory.
unsafe impl Sync for SendHandle {}

struct ActiveWatch {
    key: String,
    stop_event: SendHandle,
    thread: Option<JoinHandle<()>>,
}

impl Drop for ActiveWatch {
    fn drop(&mut self) {
        // SAFETY: Signals the watcher thread via `stop_event`, joins it, then closes the handle.
        unsafe {
            let _ = SetEvent(self.stop_event.0);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        // SAFETY: Thread has joined so nobody touches `stop_event` again.
        unsafe {
            let _ = CloseHandle(self.stop_event.0);
        }
    }
}

/// Watches the active directory via Win32 overlapped `ReadDirectoryChangesW` with 100ms debounce.
#[derive(Default)]
pub struct DirWatcher {
    active: Mutex<Option<ActiveWatch>>,
}

impl DirWatcher {
    /// Starts watching `path` cleanly, stopping any prior watch and invoking `on_change` with diffs.
    pub fn watch_with_callback<F>(&self, path: String, on_change: F) -> Result<(), AppError>
    where
        F: Fn(DirChangeEvent) + Send + 'static,
    {
        let extended = normalize_extended_path(&path)?;
        let key = canonical_cache_key(&extended);

        let wide_dir = to_wide_z(&extended);
        // SAFETY: `wide_dir` is NUL-terminated UTF-16 opening a directory for change notifications.
        let dir_handle = unsafe {
            CreateFileW(
                PCWSTR(wide_dir.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                None,
            )
        }
        .map_err(|_| {
            // SAFETY: Called immediately after `CreateFileW` failed.
            AppError::from_win32_code(unsafe { GetLastError().0 }, &path)
        })?;
        if dir_handle == INVALID_HANDLE_VALUE {
            return Err(AppError::NotFound(path));
        }

        // SAFETY: Manual-reset unnamed Win32 event initially nonsignaled.
        let stop_event = unsafe { CreateEventW(None, true, false, None) }.map_err(|e| {
            // SAFETY: Clean up `dir_handle` if event creation fails.
            let _ = unsafe { CloseHandle(dir_handle) };
            AppError::Internal(e.to_string())
        })?;

        let thread_dir = dir_handle.0 as usize;
        let thread_stop = stop_event.0 as usize;

        let prev = {
            let mut guard = self.active.lock().unwrap_or_else(|p| p.into_inner());
            guard.take()
        };
        drop(prev);

        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), AppError>>(1);
        let thread = thread::Builder::new()
            .name("luna-dir-watch".to_owned())
            .spawn(move || {
                let raw_dir = HANDLE(thread_dir as *mut c_void);
                let _keep_dir = OwnedHandle(raw_dir);
                run_watch_loop(
                    raw_dir,
                    HANDLE(thread_stop as *mut c_void),
                    extended,
                    path,
                    ready_tx,
                    on_change,
                );
            })
            .map_err(|e| {
                // SAFETY: Clean up owned handles if thread spawn failed.
                unsafe {
                    let _ = CloseHandle(dir_handle);
                    let _ = CloseHandle(stop_event);
                }
                AppError::Internal(e.to_string())
            })?;

        match ready_rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                // SAFETY: Signals watcher stop event before joining startup thread.
                let _ = unsafe { SetEvent(stop_event) };
                let _ = thread.join();
                // SAFETY: Worker thread has joined, so `stop_event` is no longer shared.
                let _ = unsafe { CloseHandle(stop_event) };
                return Err(err);
            }
            Err(_) => {
                // SAFETY: Signals watcher stop event before joining failed startup thread.
                let _ = unsafe { SetEvent(stop_event) };
                let _ = thread.join();
                // SAFETY: Worker thread has joined, so `stop_event` is no longer shared.
                let _ = unsafe { CloseHandle(stop_event) };
                return Err(AppError::Internal(
                    "Directory watcher failed to initialize".into(),
                ));
            }
        }

        let mut guard = self.active.lock().unwrap_or_else(|p| p.into_inner());
        *guard = Some(ActiveWatch {
            key,
            stop_event: SendHandle(stop_event),
            thread: Some(thread),
        });
        Ok(())
    }

    /// Stops watching if `path` is `None` or matches the currently watched directory.
    pub fn unwatch(&self, path: Option<&str>) {
        let should_stop = match path {
            None => true,
            Some(p) => {
                let target_key = normalize_extended_path(p)
                    .map(|ext| canonical_cache_key(&ext))
                    .unwrap_or_default();
                let guard = self.active.lock().unwrap_or_else(|p| p.into_inner());
                guard.as_ref().is_some_and(|w| w.key == target_key)
            }
        };
        if should_stop {
            let prev = self.active.lock().unwrap_or_else(|p| p.into_inner()).take();
            drop(prev);
        }
    }
}

fn issue_read(dir: HANDLE, buf: &mut [u8], ov: &mut OVERLAPPED) -> Result<(), u32> {
    let filter = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE
        | FILE_NOTIFY_CHANGE_ATTRIBUTES;
    // SAFETY: `dir` stays open for the loop, `buf` outlives the I/O until drained, `ov.hEvent` is valid.
    let res = unsafe {
        ReadDirectoryChangesW(
            dir,
            buf.as_mut_ptr().cast::<c_void>(),
            buf.len() as u32,
            false,
            filter,
            None,
            Some(ov),
            None,
        )
    };
    if res.is_ok() {
        Ok(())
    } else {
        // SAFETY: Called immediately after `ReadDirectoryChangesW` returned an error.
        Err(unsafe { GetLastError().0 })
    }
}

fn run_watch_loop<F>(
    dir: HANDLE,
    stop_event: HANDLE,
    extended_dir: String,
    display_path: String,
    ready_tx: std::sync::mpsc::SyncSender<Result<(), AppError>>,
    on_change: F,
) where
    F: Fn(DirChangeEvent),
{
    // SAFETY: Manual-reset unnamed event used solely for overlapped directory reads.
    let io_event_raw = match unsafe { CreateEventW(None, true, false, None) } {
        Ok(h) => h,
        Err(e) => {
            let _ = ready_tx.send(Err(AppError::Internal(e.to_string())));
            return;
        }
    };
    let _io_event_guard = OwnedHandle(io_event_raw);

    let start_span = crate::perf_log::PerfSpan::start("watch_start");
    let mut known = snapshot_dir_entries(&extended_dir).unwrap_or_default();
    start_span.finish(&format!("path={display_path} entries={}", known.len()));
    let mut buf = vec![0u8; 64 * 1024];
    let mut ov = OVERLAPPED {
        hEvent: io_event_raw,
        ..Default::default()
    };
    if let Err(code) = issue_read(dir, &mut buf, &mut ov) {
        let _ = ready_tx.send(Err(AppError::from_win32_code(code, &display_path)));
        return;
    }
    let _ = ready_tx.send(Ok(()));

    let handles = [stop_event, io_event_raw];
    let mut pending: HashMap<String, PendingKind> = HashMap::new();
    let mut first_pending_at: Option<std::time::Instant> = None;

    loop {
        let timeout_ms = if pending.is_empty() {
            first_pending_at = None;
            INFINITE
        } else {
            let since = first_pending_at.get_or_insert_with(std::time::Instant::now);
            let rem = MAX_DEBOUNCE_MS.saturating_sub(since.elapsed().as_millis() as u64);
            (DEBOUNCE_MS as u64).min(rem.max(1)) as u32
        };
        // SAFETY: Both handles remain valid for the duration of the loop.
        let wait = unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) };
        if wait == WAIT_OBJECT_0 {
            // SAFETY: Drain canceled overlapped read before `ov` and `buf` go out of scope.
            unsafe {
                let _ = CancelIoEx(dir, Some(&raw const ov));
                let mut _bytes = 0u32;
                let _ = GetOverlappedResult(dir, &raw const ov, &mut _bytes, true);
            }
            break;
        }
        if wait == windows::Win32::Foundation::WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
            let mut bytes = 0u32;
            // SAFETY: `io_event_raw` signaled completion of the pending `ov`.
            let res = unsafe { GetOverlappedResult(dir, &raw const ov, &mut bytes, false) };
            let err_code = if res.is_err() {
                // SAFETY: Called immediately after `GetOverlappedResult` returned an error.
                unsafe { GetLastError().0 }
            } else {
                0
            };
            // SAFETY: Resets manual-reset event before re-arming `ReadDirectoryChangesW`.
            let _ = unsafe { ResetEvent(io_event_raw) };
            if should_full_resync(res.is_ok(), err_code, bytes) {
                // Win32 ReadDirectoryChangesW signals notification buffer overflow either by
                // returning 0 bytes transferred or failing with ERROR_NOTIFY_ENUM_DIR (1022).
                // Re-enumerate the directory via FindFirstFileExW to emit an exact diff and keep watching.
                pending.clear();
                first_pending_at = None;
                resync_directory(&extended_dir, &display_path, &mut known, &on_change);
            } else if res.is_err() {
                break;
            } else {
                collect_records(&buf, bytes as usize, &mut pending);
                if !pending.is_empty() {
                    first_pending_at.get_or_insert_with(std::time::Instant::now);
                }
            }
            ov = OVERLAPPED {
                hEvent: io_event_raw,
                ..Default::default()
            };
            if let Err(code) = issue_read(dir, &mut buf, &mut ov) {
                if code == ERROR_NOTIFY_ENUM_DIR.0 {
                    pending.clear();
                    first_pending_at = None;
                    resync_directory(&extended_dir, &display_path, &mut known, &on_change);
                    ov = OVERLAPPED {
                        hEvent: io_event_raw,
                        ..Default::default()
                    };
                    if issue_read(dir, &mut buf, &mut ov).is_err() {
                        break;
                    }
                } else {
                    flush_pending(
                        &mut pending,
                        &mut known,
                        &extended_dir,
                        &display_path,
                        &on_change,
                    );
                    break;
                }
            }
            let max_window_elapsed = first_pending_at
                .is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(MAX_DEBOUNCE_MS));
            if pending.len() >= MAX_PENDING_BEFORE_FLUSH || max_window_elapsed {
                flush_pending(
                    &mut pending,
                    &mut known,
                    &extended_dir,
                    &display_path,
                    &on_change,
                );
                first_pending_at = None;
            }
        } else if wait == WAIT_TIMEOUT {
            flush_pending(
                &mut pending,
                &mut known,
                &extended_dir,
                &display_path,
                &on_change,
            );
            first_pending_at = None;
        } else {
            break;
        }
    }
}
