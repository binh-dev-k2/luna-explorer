use crate::error::AppError;
use crate::model::{CancelToken, DirBatch, FileEntry};
use std::ffi::c_void;
use std::path::Path;
use tauri::ipc::Channel;
use windows::core::{Error as WinError, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, ERROR_PATH_NOT_FOUND, FILETIME,
    HANDLE, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
    GetFileAttributesW, FILE_ATTRIBUTE_DIRECTORY, FIND_FIRST_EX_LARGE_FETCH,
    INVALID_FILE_ATTRIBUTES, WIN32_FIND_DATAW,
};

/// Number of entries per IPC batch streamed to the frontend.
pub const BATCH_SIZE: usize = 2000;

pub(crate) struct FindHandle(HANDLE);

impl Drop for FindHandle {
    fn drop(&mut self) {
        // SAFETY: `self.0` was returned by `FindFirstFileExW` and has not been closed yet.
        let _ = unsafe { FindClose(self.0) };
    }
}

/// Converts a Windows path (standard, relative, UNC, or `\\?\`) into normalized extended-length form.
pub fn normalize_extended_path(raw: &str) -> Result<String, AppError> {
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(AppError::InvalidPath(raw.to_owned()));
    }
    let normalized = raw.replace('/', "\\");
    if let Some(unc_body) = normalized.strip_prefix(r"\\?\UNC\") {
        return Ok(format!(r"\\?\UNC\{}", collapse_unc_body(unc_body, raw)?));
    }
    if let Some(extended_body) = normalized.strip_prefix(r"\\?\") {
        return format_drive_extended(extended_body, raw);
    }
    if let Some(unc_body) = normalized.strip_prefix(r"\\") {
        return Ok(format!(r"\\?\UNC\{}", collapse_unc_body(unc_body, raw)?));
    }
    if is_drive_prefixed(&normalized) {
        return format_drive_extended(&normalized, raw);
    }
    let cwd = std::env::current_dir().map_err(|e| AppError::Internal(e.to_string()))?;
    let joined = cwd.join(&normalized);
    format_drive_extended(&joined.to_string_lossy(), raw)
}

fn is_drive_prefixed(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn format_drive_extended(body: &str, raw: &str) -> Result<String, AppError> {
    if !is_drive_prefixed(body) {
        return Err(AppError::InvalidPath(raw.to_owned()));
    }
    let mut chars = body.chars();
    let drive = chars.next().unwrap_or_default().to_ascii_uppercase();
    let rest = body.get(2..).unwrap_or("");
    let rest_with_slash = if rest.is_empty() { "\\" } else { rest };
    if !rest_with_slash.starts_with('\\') {
        return Err(AppError::InvalidPath(raw.to_owned()));
    }
    let collapsed = collapse_segments(rest_with_slash);
    if collapsed.is_empty() {
        Ok(format!(r"\\?\{drive}:\"))
    } else {
        Ok(format!(r"\\?\{drive}:\{collapsed}"))
    }
}

fn collapse_unc_body(body: &str, raw: &str) -> Result<String, AppError> {
    let parts: Vec<&str> = body.split('\\').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 {
        return Err(AppError::InvalidPath(raw.to_owned()));
    }
    let share_root = format!("{}\\{}", parts[0], parts[1]);
    let tail = parts[2..].join("\\");
    let collapsed_tail = collapse_segments(&tail);
    if collapsed_tail.is_empty() {
        Ok(share_root)
    } else {
        Ok(format!("{share_root}\\{collapsed_tail}"))
    }
}

fn collapse_segments(path_part: &str) -> String {
    let mut stack: Vec<&str> = Vec::new();
    for seg in path_part.split('\\') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            s => stack.push(s),
        }
    }
    stack.join("\\")
}

/// Converts a Win32 `FILETIME` (100ns ticks since 1601-01-01) to Unix milliseconds.
pub fn filetime_to_unix_ms(ft: FILETIME) -> i64 {
    const EPOCH_OFFSET_100NS: i128 = 116_444_736_000_000_000;
    let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    if ticks == 0 {
        return 0;
    }
    let diff = i128::from(ticks) - EPOCH_OFFSET_100NS;
    (diff / 10_000) as i64
}

fn extract_ext(name: &str, is_dir: bool) -> String {
    if is_dir {
        return String::new();
    }
    Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

pub(crate) fn decode_wide_cstr(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub(crate) fn to_wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn build_search_pattern(extended_dir: &str) -> Vec<u16> {
    if extended_dir.ends_with('\\') {
        to_wide_z(&format!("{extended_dir}*"))
    } else {
        to_wide_z(&format!("{extended_dir}\\*"))
    }
}

fn extract_win32_code(err: &WinError) -> u32 {
    WIN32_ERROR::from_error(err)
        .map(|w| w.0)
        .unwrap_or(err.code().0 as u32)
}

fn entry_from_find_data(data: &WIN32_FIND_DATAW) -> Option<FileEntry> {
    let name = decode_wide_cstr(&data.cFileName);
    if name == "." || name == ".." {
        return None;
    }
    let attrs = data.dwFileAttributes;
    let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
    let size = if is_dir {
        0
    } else {
        (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow)
    };
    let ext = extract_ext(&name, is_dir);
    Some(FileEntry {
        name,
        is_dir,
        size,
        modified: filetime_to_unix_ms(data.ftLastWriteTime),
        created: filetime_to_unix_ms(data.ftCreationTime),
        attrs,
        ext,
    })
}

fn probe_find_failure(extended_dir: &str, display_path: &str, code: u32) -> Result<bool, AppError> {
    if code != ERROR_FILE_NOT_FOUND.0 && code != ERROR_PATH_NOT_FOUND.0 {
        return Err(AppError::from_win32_code(code, display_path));
    }
    let wide = to_wide_z(extended_dir);
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 directory path.
    let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    if attrs == INVALID_FILE_ATTRIBUTES {
        // SAFETY: Called immediately after `GetFileAttributesW` returned `INVALID_FILE_ATTRIBUTES`.
        let attr_err = unsafe { GetLastError().0 };
        return Err(AppError::from_win32_code(attr_err, display_path));
    }
    if (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
        return Ok(true);
    }
    Err(AppError::NotADirectory(display_path.to_owned()))
}

pub(crate) fn open_find_handle(
    extended_dir: &str,
    display_path: &str,
    data: &mut WIN32_FIND_DATAW,
) -> Result<Option<FindHandle>, AppError> {
    let pattern = build_search_pattern(extended_dir);
    // SAFETY: `pattern` is NUL-terminated UTF-16 and `data` is a valid mutable `WIN32_FIND_DATAW`.
    let res = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&raw mut *data).cast::<c_void>(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    match res {
        Ok(handle) => Ok(Some(FindHandle(handle))),
        Err(err) => {
            let code = extract_win32_code(&err);
            let is_empty_dir = probe_find_failure(extended_dir, display_path, code)?;
            if is_empty_dir {
                Ok(None)
            } else {
                Err(AppError::from_win32_code(code, display_path))
            }
        }
    }
}

pub(crate) fn find_next_entry(
    handle: &FindHandle,
    data: &mut WIN32_FIND_DATAW,
    path: &str,
) -> Result<bool, AppError> {
    // SAFETY: `handle.0` is an open find handle and `data` is valid mutable memory.
    let Err(err) = (unsafe { FindNextFileW(handle.0, &raw mut *data) }) else {
        return Ok(true);
    };
    let code = extract_win32_code(&err);
    if code == ERROR_NO_MORE_FILES.0 {
        return Ok(false);
    }
    Err(AppError::from_win32_code(code, path))
}

/// Synchronously enumerates `path` using `FindFirstFileExW` and emits batches to `on_batch`.
pub fn stream_dir_sync<F>(
    path: &str,
    request_id: u64,
    batch_size: usize,
    cancel: &CancelToken,
    mut on_batch: F,
) -> Result<(), AppError>
where
    F: FnMut(DirBatch) -> Result<(), AppError>,
{
    let extended_dir = normalize_extended_path(path)?;
    let eff_batch = batch_size.max(1);
    let make_batch = |entries, done| DirBatch {
        request_id,
        entries,
        done,
    };
    let mut data = WIN32_FIND_DATAW::default();
    let Some(handle) = open_find_handle(&extended_dir, path, &mut data)? else {
        return on_batch(make_batch(Vec::new(), true));
    };
    let mut batch = Vec::with_capacity(eff_batch);
    while !cancel.is_cancelled() {
        if let Some(entry) = entry_from_find_data(&data) {
            batch.push(entry);
            if batch.len() >= eff_batch {
                let full = std::mem::replace(&mut batch, Vec::with_capacity(eff_batch));
                on_batch(make_batch(full, false))?;
            }
        }
        if !find_next_entry(&handle, &mut data, path)? {
            break;
        }
    }
    if cancel.is_cancelled() {
        return Ok(());
    }
    on_batch(make_batch(batch, true))
}

/// Fetches a single immediate entry inside `extended_dir` via `FindFirstFileExW`.
pub fn stat_entry(extended_dir: &str, name: &str) -> Option<FileEntry> {
    if name.is_empty() || name.contains(['\\', '/', '*', '?']) {
        return None;
    }
    let query_path = if extended_dir.ends_with('\\') {
        format!("{extended_dir}{name}")
    } else {
        format!("{extended_dir}\\{name}")
    };
    let wide = to_wide_z(&query_path);
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: `wide` is NUL-terminated UTF-16 and `data` is a valid mutable `WIN32_FIND_DATAW`.
    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(wide.as_ptr()),
            FindExInfoBasic,
            (&raw mut data).cast::<c_void>(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    }
    .ok()?;
    let _guard = FindHandle(handle);
    entry_from_find_data(&data)
}

/// Lists directory contents in a blocking worker thread and streams batches via Tauri `Channel`.
pub async fn list_dir(
    path: String,
    request_id: u64,
    channel: Channel<DirBatch>,
    cancel: CancelToken,
) -> Result<(), AppError> {
    tokio::task::spawn_blocking(move || {
        stream_dir_sync(&path, request_id, BATCH_SIZE, &cancel, |batch| {
            channel
                .send(batch)
                .map_err(|e| AppError::Channel(e.to_string()))
        })
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))?
}
