use crate::error::AppError;
use crate::fs::ops;
use crate::fs::ops_progress::{FileOpProgressReporter, ProgressEmitFn};
use crate::model::{CancelToken, FileOpKind};
use crate::shell::sta::StaRunner;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{copy_nonoverlapping, write_bytes};
use std::thread;
use std::time::Duration;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, POINT};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY, DROPEFFECT_MOVE};
use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};

struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: Paired with a successful `OpenClipboard(None)` call on this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

struct GlobalLockGuard(HGLOBAL);

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` was successfully locked via `GlobalLock` on this scope.
        let _ = unsafe { GlobalUnlock(self.0) };
    }
}

fn open_clipboard_retry() -> Result<ClipboardGuard, AppError> {
    for attempt in 0..8 {
        // SAFETY: Passing `None` associates clipboard ownership cleanly with current task.
        if unsafe { OpenClipboard(None) }.is_ok() {
            return Ok(ClipboardGuard);
        }
        if attempt < 7 {
            thread::sleep(Duration::from_millis(15));
        }
    }
    Err(AppError::Internal(
        "Không thể mở bộ nhớ tạm Windows (Clipboard)".to_owned(),
    ))
}

fn pack_hdrop_global(paths: &[String]) -> Result<HGLOBAL, AppError> {
    let mut wide_chars: Vec<u16> = Vec::new();
    for p in paths {
        if !p.is_empty() {
            wide_chars.extend(p.encode_utf16());
            wide_chars.push(0);
        }
    }
    wide_chars.push(0);

    let header_bytes = size_of::<DROPFILES>();
    let total_bytes = header_bytes + wide_chars.len() * size_of::<u16>();
    // SAFETY: Allocates movable zeroed global memory owned by caller until `SetClipboardData` succeeds.
    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes) }
        .map_err(|e| AppError::Internal(e.to_string()))?;

    // SAFETY: `hmem` is freshly allocated and valid for `total_bytes`.
    let ptr = unsafe { GlobalLock(hmem) };
    if ptr.is_null() {
        // SAFETY: `hmem` has not been handed to clipboard yet.
        let _ = unsafe { GlobalFree(Some(hmem)) };
        return Err(AppError::Internal("GlobalLock failed for CF_HDROP".into()));
    }
    let _lock = GlobalLockGuard(hmem);
    // SAFETY: `ptr` points to `total_bytes` aligned writable global memory.
    unsafe {
        write_bytes(ptr.cast::<u8>(), 0, total_bytes);
        let drop_header = DROPFILES {
            pFiles: header_bytes as u32,
            pt: POINT { x: 0, y: 0 },
            fNC: BOOL(0),
            fWide: BOOL(1),
        };
        copy_nonoverlapping(
            (&raw const drop_header).cast::<u8>(),
            ptr.cast::<u8>(),
            header_bytes,
        );
        copy_nonoverlapping(
            wide_chars.as_ptr().cast::<u8>(),
            ptr.cast::<u8>().add(header_bytes),
            wide_chars.len() * size_of::<u16>(),
        );
    }
    Ok(hmem)
}

fn pack_drop_effect_global(cut: bool) -> Result<HGLOBAL, AppError> {
    let effect: u32 = if cut {
        DROPEFFECT_MOVE.0
    } else {
        DROPEFFECT_COPY.0
    };
    // SAFETY: Allocates 4-byte global handle for `Preferred DropEffect`.
    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size_of::<u32>()) }
        .map_err(|e| AppError::Internal(e.to_string()))?;
    // SAFETY: Locks freshly allocated 4-byte global memory.
    let ptr = unsafe { GlobalLock(hmem) };
    if ptr.is_null() {
        // SAFETY: `hmem` has not been handed to clipboard yet.
        let _ = unsafe { GlobalFree(Some(hmem)) };
        return Err(AppError::Internal(
            "GlobalLock failed for DropEffect".into(),
        ));
    }
    let _lock = GlobalLockGuard(hmem);
    // SAFETY: `ptr` holds at least 4 writable bytes.
    unsafe {
        copy_nonoverlapping((&raw const effect).cast::<u8>(), ptr.cast::<u8>(), 4);
    }
    Ok(hmem)
}

/// Writes Windows Explorer-compatible `CF_HDROP` + `Preferred DropEffect` entries to clipboard.
pub fn write_clipboard_files_sync(paths: &[String], cut: bool) -> Result<(), AppError> {
    if paths.is_empty() {
        return Err(AppError::InvalidPath("Danh sách tệp trống".into()));
    }
    let _guard = open_clipboard_retry()?;
    // SAFETY: Clipboard is open and owned exclusively within `_guard`.
    unsafe { EmptyClipboard() }.map_err(|e| AppError::Internal(e.to_string()))?;

    let hdrop = pack_hdrop_global(paths)?;
    // SAFETY: On success Windows takes ownership of `hdrop`; on error we free it.
    if let Err(e) = unsafe { SetClipboardData(u32::from(CF_HDROP.0), Some(HANDLE(hdrop.0))) } {
        // SAFETY: `SetClipboardData` failed so ownership remained ours.
        let _ = unsafe { GlobalFree(Some(hdrop)) };
        return Err(AppError::Internal(e.to_string()));
    }

    // SAFETY: Constant NUL-terminated UTF-16 clipboard format name.
    let fmt = unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) };
    if fmt != 0 {
        let heffect = pack_drop_effect_global(cut)?;
        // SAFETY: On success Windows takes ownership of `heffect`.
        if unsafe { SetClipboardData(fmt, Some(HANDLE(heffect.0))) }.is_err() {
            // SAFETY: `SetClipboardData` failed so ownership remained ours.
            let _ = unsafe { GlobalFree(Some(heffect)) };
        }
    }
    Ok(())
}

/// Reads Explorer-compatible `CF_HDROP` paths and cut/copy effect flag from Windows clipboard.
pub fn read_clipboard_files_sync() -> Result<(Vec<String>, bool), AppError> {
    let _guard = open_clipboard_retry()?;
    // SAFETY: Clipboard is open within `_guard`.
    if unsafe { IsClipboardFormatAvailable(u32::from(CF_HDROP.0)) }.is_err() {
        return Ok((Vec::new(), false));
    }
    // SAFETY: Verified `CF_HDROP` format is available.
    let handle = unsafe { GetClipboardData(u32::from(CF_HDROP.0)) }
        .map_err(|e| AppError::Internal(e.to_string()))?;
    let hdrop = HDROP(handle.0);
    // SAFETY: `hdrop` is a valid clipboard `HDROP` handle while clipboard remains open.
    let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) };
    let mut paths = Vec::with_capacity(count as usize);
    for idx in 0..count {
        // SAFETY: Queries required UTF-16 buffer length excluding trailing NUL.
        let len = unsafe { DragQueryFileW(hdrop, idx, None) };
        if len == 0 {
            continue;
        }
        let mut buf = vec![0u16; len as usize + 1];
        // SAFETY: `buf` is allocated with `len + 1` UTF-16 elements.
        let copied = unsafe { DragQueryFileW(hdrop, idx, Some(&mut buf)) };
        if copied > 0 {
            paths.push(String::from_utf16_lossy(&buf[..copied as usize]));
        }
    }

    let mut is_cut = false;
    // SAFETY: Constant NUL-terminated UTF-16 format name.
    let fmt = unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) };
    if fmt != 0 {
        // SAFETY: Clipboard is open within `_guard` and `fmt` is a registered clipboard format.
        if let Ok(eff_handle) = unsafe { GetClipboardData(fmt) } {
            let hglobal = HGLOBAL(eff_handle.0);
            // SAFETY: Clipboard owns `hglobal` while `_guard` stays alive.
            let ptr: *const c_void = unsafe { GlobalLock(hglobal) };
            if !ptr.is_null() {
                let _lock = GlobalLockGuard(hglobal);
                // SAFETY: `Preferred DropEffect` stores a 32-bit `DROPEFFECT` bitmask.
                let effect = unsafe { std::ptr::read_unaligned(ptr.cast::<u32>()) };
                is_cut = (effect & DROPEFFECT_MOVE.0) != 0 && (effect & DROPEFFECT_COPY.0) == 0;
            }
        }
    }
    Ok((paths, is_cut))
}

/// Clears the Windows clipboard safely.
pub fn clear_clipboard_sync() -> Result<(), AppError> {
    let _guard = open_clipboard_retry()?;
    // SAFETY: Clipboard is open within `_guard`.
    unsafe { EmptyClipboard() }.map_err(|e| AppError::Internal(e.to_string()))
}

/// Copies or cuts `paths` onto the native Windows clipboard (`CF_HDROP`).
pub async fn clipboard_copy(paths: Vec<String>, cut: bool) -> Result<(), AppError> {
    tokio::task::spawn_blocking(move || write_clipboard_files_sync(&paths, cut))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
}

/// Pastes clipboard files (`CF_HDROP`) into `dest` via `IFileOperation` and returns pasted source paths.
pub async fn clipboard_paste(dest: String, sta: &StaRunner) -> Result<Vec<String>, AppError> {
    clipboard_paste_with_progress(dest, sta, None).await
}

/// Pastes clipboard files with optional COM progress sink updates and cooperative cancellation.
pub async fn clipboard_paste_with_progress(
    dest: String,
    sta: &StaRunner,
    progress_cfg: Option<(u64, CancelToken, ProgressEmitFn)>,
) -> Result<Vec<String>, AppError> {
    let (paths, is_cut) = tokio::task::spawn_blocking(read_clipboard_files_sync)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))??;
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let kind = if is_cut {
        FileOpKind::Move
    } else {
        FileOpKind::Copy
    };
    let reporter = progress_cfg.map(|(op_id, cancel, emit)| {
        FileOpProgressReporter::new(op_id, kind, paths.len(), cancel, emit)
    });
    let result_paths = paths.clone();
    let res = ops::run_file_op_with_progress(kind, paths, Some(dest), sta, reporter.clone()).await;
    if let Some(ref p) = reporter {
        if let Err(ref err) = res {
            p.emit_terminal(matches!(err, AppError::Cancelled));
        } else {
            p.emit_terminal(false);
        }
    }
    res?;
    if is_cut {
        let _ = tokio::task::spawn_blocking(clear_clipboard_sync).await;
    }
    Ok(result_paths)
}

/// Writes Unicode text onto the Windows clipboard (`CF_UNICODETEXT`).
pub fn write_clipboard_text_sync(text: &str) -> Result<(), AppError> {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let total_bytes = wide.len() * size_of::<u16>();

    // SAFETY: Allocates movable zeroed global memory sized for UTF-16 string + NUL.
    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes) }
        .map_err(|e| AppError::Internal(e.to_string()))?;
    // SAFETY: `hmem` is freshly allocated for `total_bytes`.
    let ptr = unsafe { GlobalLock(hmem) };
    if ptr.is_null() {
        // SAFETY: `hmem` has not been handed to Windows clipboard yet.
        let _ = unsafe { GlobalFree(Some(hmem)) };
        return Err(AppError::Internal(
            "GlobalLock failed for CF_UNICODETEXT".into(),
        ));
    }
    {
        let _lock = GlobalLockGuard(hmem);
        // SAFETY: `ptr` points to `total_bytes` writable bytes.
        unsafe {
            copy_nonoverlapping(wide.as_ptr().cast::<u8>(), ptr.cast::<u8>(), total_bytes);
        }
    }

    let _guard = open_clipboard_retry()?;
    // SAFETY: Clipboard is open and owned exclusively within `_guard`.
    unsafe { EmptyClipboard() }.map_err(|e| AppError::Internal(e.to_string()))?;
    // SAFETY: On success Windows takes ownership of `hmem`; only free on failure.
    if let Err(e) = unsafe { SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(hmem.0))) } {
        // SAFETY: `SetClipboardData` failed so ownership remained ours.
        let _ = unsafe { GlobalFree(Some(hmem)) };
        return Err(AppError::Internal(e.to_string()));
    }
    Ok(())
}

/// Reads Unicode text (`CF_UNICODETEXT`) from the Windows clipboard.
pub fn read_clipboard_text_sync() -> Result<String, AppError> {
    let _guard = open_clipboard_retry()?;
    // SAFETY: Clipboard is open within `_guard`.
    if unsafe { IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT.0)) }.is_err() {
        return Ok(String::new());
    }
    // SAFETY: Verified `CF_UNICODETEXT` is available.
    let handle = unsafe { GetClipboardData(u32::from(CF_UNICODETEXT.0)) }
        .map_err(|e| AppError::Internal(e.to_string()))?;
    let hglobal = HGLOBAL(handle.0);
    // SAFETY: Clipboard owns `hglobal` while `_guard` stays alive.
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        return Ok(String::new());
    }
    let _lock = GlobalLockGuard(hglobal);
    let wide_ptr = ptr.cast::<u16>();
    let mut len = 0usize;
    // SAFETY: Clipboard `CF_UNICODETEXT` is NUL-terminated UTF-16.
    while unsafe { *wide_ptr.add(len) } != 0 && len < 65_536 {
        len += 1;
    }
    // SAFETY: Reads valid `len` code units within the locked global block.
    let slice = unsafe { std::slice::from_raw_parts(wide_ptr, len) };
    Ok(String::from_utf16_lossy(slice))
}
