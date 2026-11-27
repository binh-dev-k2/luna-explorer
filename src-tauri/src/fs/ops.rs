use crate::error::AppError;
use crate::fs::list::normalize_extended_path;
use crate::fs::ops_progress::FileOpProgressReporter;
use crate::model::{FileOpKind, FileOpPhase};
use crate::shell::sta::{ComGuard, StaRunner};
use std::path::Path;
use std::thread;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName,
    COPYENGINE_E_USER_CANCELLED, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION,
    FOF_NOCONFIRMMKDIR, FOF_NOERRORUI, FOF_RENAMEONCOLLISION, FOF_SILENT,
};

const INVALID_WIN_CHARS: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// Validates a file or directory leaf name against Windows naming rules.
pub fn validate_new_name(name: &str) -> Result<&str, AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return Err(AppError::InvalidName(name.to_owned()));
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err(AppError::InvalidName(name.to_owned()));
    }
    if name
        .chars()
        .any(|c| c.is_control() || INVALID_WIN_CHARS.contains(&c))
    {
        return Err(AppError::InvalidName(name.to_owned()));
    }
    Ok(name)
}

fn to_shell_item(path: &str) -> Result<IShellItem, AppError> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 path passed synchronously to `SHCreateItemFromParsingName`.
    unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }
        .map_err(|e| AppError::from_win32_code(e.code().0 as u32, path))
}

fn create_file_op(flags: u32) -> Result<IFileOperation, AppError> {
    // SAFETY: Executed exclusively on an STA thread where COM is initialized.
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        .map_err(|e| AppError::Internal(e.to_string()))?;
    // SAFETY: `op` is a valid `IFileOperation` instance and `flags` combines `FOF_*`/`FOFX_*`.
    unsafe { op.SetOperationFlags(std::mem::transmute_copy(&flags)) }
        .map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(op)
}

fn same_parent_dir(sources: &[String], dest_dir: &str) -> bool {
    let Ok(dest_norm) = normalize_extended_path(dest_dir) else {
        return false;
    };
    let dest_trimmed = dest_norm.trim_end_matches('\\');
    sources.iter().any(|src| {
        let Ok(src_norm) = normalize_extended_path(src) else {
            return false;
        };
        let src_trimmed = src_norm.trim_end_matches('\\');
        src_trimmed
            .rsplit_once('\\')
            .is_some_and(|(parent, _)| parent.eq_ignore_ascii_case(dest_trimmed))
    })
}

fn perform_rename(source: &str, new_name: &str) -> Result<(), AppError> {
    validate_new_name(new_name)?;
    let op = create_file_op((FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0)?;
    let item = to_shell_item(source)?;
    let wide_name: Vec<u16> = new_name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `item` is a valid `IShellItem` and `wide_name` is NUL-terminated UTF-16.
    unsafe { op.RenameItem(&item, PCWSTR(wide_name.as_ptr()), None) }
        .map_err(|e| AppError::from_win32_code(e.code().0 as u32, source))?;
    // SAFETY: Queued operation is valid and executed synchronously on STA thread.
    unsafe { op.PerformOperations() }
        .map_err(|e| AppError::from_win32_code(e.code().0 as u32, source))
}

fn map_perform_err(
    err: windows::core::Error,
    progress: Option<&FileOpProgressReporter>,
    target: &str,
) -> AppError {
    if progress.is_some_and(FileOpProgressReporter::is_cancelled)
        || err.code() == COPYENGINE_E_USER_CANCELLED
    {
        return AppError::Cancelled;
    }
    AppError::from_win32_code(err.code().0 as u32, target)
}

fn check_queue_cancelled(
    idx: usize,
    progress: Option<&FileOpProgressReporter>,
) -> Result<(), AppError> {
    if idx.is_multiple_of(32) && progress.is_some_and(FileOpProgressReporter::is_cancelled) {
        return Err(AppError::Cancelled);
    }
    Ok(())
}

fn perform_delete(
    sources: &[String],
    recycle: bool,
    progress: Option<FileOpProgressReporter>,
) -> Result<(), AppError> {
    if let Some(ref p) = progress {
        p.emit_phase(FileOpPhase::Preparing, 0, None);
    }
    let flags = if recycle {
        (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 | FOFX_RECYCLEONDELETE.0
    } else {
        (FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0
    };
    let op = create_file_op(flags)?;
    for (idx, src) in sources.iter().enumerate() {
        check_queue_cancelled(idx, progress.as_ref())?;
        let item = to_shell_item(src)?;
        // SAFETY: `item` is a valid `IShellItem` queued for deletion.
        unsafe { op.DeleteItem(&item, None) }
            .map_err(|e| AppError::from_win32_code(e.code().0 as u32, src))?;
    }
    let _advise = match progress.as_ref() {
        Some(p) => Some(p.attach(&op)?),
        None => None,
    };
    let first_target = sources.first().map(String::as_str).unwrap_or("");
    // SAFETY: Queued operations are valid and executed synchronously on STA thread.
    unsafe { op.PerformOperations() }
        .map_err(|e| map_perform_err(e, progress.as_ref(), first_target))
}

fn perform_new_item(parent_dir: &str, item_name: &str, attrs: u32) -> Result<(), AppError> {
    validate_new_name(item_name)?;
    let norm_parent = normalize_extended_path(parent_dir)?;
    if Path::new(&norm_parent).join(item_name).exists() {
        return Err(AppError::AlreadyExists(item_name.to_owned()));
    }
    let op = create_file_op((FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0)?;
    let parent_item = to_shell_item(parent_dir)?;
    let wide_name: Vec<u16> = item_name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `parent_item` is a valid directory `IShellItem` and `wide_name` is NUL-terminated.
    unsafe {
        op.NewItem(
            &parent_item,
            attrs,
            PCWSTR(wide_name.as_ptr()),
            PCWSTR::null(),
            None,
        )
    }
    .map_err(|e| AppError::from_win32_code(e.code().0 as u32, parent_dir))?;
    // SAFETY: Queued NewItem is valid and executed synchronously on STA thread.
    unsafe { op.PerformOperations() }
        .map_err(|e| AppError::from_win32_code(e.code().0 as u32, parent_dir))
}

fn perform_transfer(
    sources: &[String],
    dest_dir: &str,
    is_move: bool,
    progress: Option<FileOpProgressReporter>,
) -> Result<(), AppError> {
    if let Some(ref p) = progress {
        p.emit_phase(FileOpPhase::Preparing, 0, None);
    }
    let mut flags = (FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR).0;
    if !is_move && same_parent_dir(sources, dest_dir) {
        flags |= FOF_RENAMEONCOLLISION.0;
    }
    let op = create_file_op(flags)?;
    let dest_item = to_shell_item(dest_dir)?;
    for (idx, src) in sources.iter().enumerate() {
        check_queue_cancelled(idx, progress.as_ref())?;
        let item = to_shell_item(src)?;
        // SAFETY: `item` and `dest_item` are valid `IShellItem` instances on this STA thread.
        let res = unsafe {
            if is_move {
                op.MoveItem(&item, &dest_item, PCWSTR::null(), None)
            } else {
                op.CopyItem(&item, &dest_item, PCWSTR::null(), None)
            }
        };
        res.map_err(|e| AppError::from_win32_code(e.code().0 as u32, src))?;
    }
    let _advise = match progress.as_ref() {
        Some(p) => Some(p.attach(&op)?),
        None => None,
    };
    // SAFETY: Queued Copy/Move items are valid and executed synchronously on dedicated STA thread.
    unsafe { op.PerformOperations() }.map_err(|e| map_perform_err(e, progress.as_ref(), dest_dir))
}

async fn run_dedicated_sta<F>(job: F) -> Result<(), AppError>
where
    F: FnOnce() -> Result<(), AppError> + Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    thread::Builder::new()
        .name("luna-file-transfer".to_owned())
        .spawn(move || {
            let _com_guard = ComGuard::enter();
            let _ = tx.send(job());
        })
        .map_err(|e| AppError::Internal(e.to_string()))?;
    rx.await.map_err(|e| AppError::Internal(e.to_string()))?
}

/// Runs filesystem operations (`copy`, `move`, `delete`, `recycle`, `rename`, `mkdir`, `newFile`) via `IFileOperation`.
pub async fn run_file_op(
    kind: FileOpKind,
    sources: Vec<String>,
    dest: Option<String>,
    sta: &StaRunner,
) -> Result<(), AppError> {
    run_file_op_with_progress(kind, sources, dest, sta, None).await
}

/// Runs filesystem operations with optional COM progress sink reporting and cooperative cancellation.
pub async fn run_file_op_with_progress(
    kind: FileOpKind,
    sources: Vec<String>,
    dest: Option<String>,
    sta: &StaRunner,
    progress: Option<FileOpProgressReporter>,
) -> Result<(), AppError> {
    if sources.is_empty() {
        return Err(AppError::InvalidPath("Danh sách tệp trống".into()));
    }
    match kind {
        FileOpKind::Copy | FileOpKind::Move => {
            let dest_dir = dest
                .filter(|d| !d.trim().is_empty())
                .ok_or_else(|| AppError::InvalidPath("Thiếu thư mục đích".into()))?;
            let is_move = kind == FileOpKind::Move;
            run_dedicated_sta(move || perform_transfer(&sources, &dest_dir, is_move, progress))
                .await
        }
        FileOpKind::Mkdir | FileOpKind::NewFile => {
            let item_name = dest.ok_or_else(|| AppError::InvalidName(String::new()))?;
            let attrs = if kind == FileOpKind::Mkdir {
                FILE_ATTRIBUTE_DIRECTORY.0
            } else {
                FILE_ATTRIBUTE_NORMAL.0
            };
            sta.run_with_timeout("file_op", Duration::from_secs(30), move || {
                perform_new_item(&sources[0], &item_name, attrs)
            })
            .await
        }
        FileOpKind::Rename => {
            let new_name = dest.ok_or_else(|| AppError::InvalidName(String::new()))?;
            sta.run_with_timeout("file_op", Duration::from_secs(30), move || {
                perform_rename(&sources[0], &new_name)
            })
            .await
        }
        FileOpKind::Recycle => {
            run_dedicated_sta(move || perform_delete(&sources, true, progress)).await
        }
        FileOpKind::Delete => {
            run_dedicated_sta(move || perform_delete(&sources, false, progress)).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CancelToken, FileOpProgressEvent};
    use std::sync::{Arc, Mutex};

    #[test]
    fn validates_windows_leaf_names() {
        assert!(validate_new_name("notes.txt").is_ok());
        assert!(validate_new_name(".env").is_ok());
        assert!(validate_new_name("  ").is_err());
        assert!(validate_new_name("bad:name").is_err());
        assert!(validate_new_name("trailing.").is_err());
    }

    #[test]
    fn creates_new_file_and_rejects_duplicate() {
        let _com = ComGuard::enter();
        let dir = std::env::temp_dir().join(format!("luna_ops_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let dir_str = dir.to_string_lossy().into_owned();

        perform_new_item(&dir_str, "sample.txt", FILE_ATTRIBUTE_NORMAL.0).expect("create file");
        assert!(dir.join("sample.txt").is_file());

        let dup = perform_new_item(&dir_str, "sample.txt", FILE_ATTRIBUTE_NORMAL.0);
        assert!(matches!(dup, Err(AppError::AlreadyExists(_))));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bulk_delete_reports_progress_and_deletes_all_items() {
        let dir = std::env::temp_dir().join(format!("luna_bulk_prog_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create bulk dir");
        let mut sources = Vec::with_capacity(25);
        for i in 0..25 {
            let p = dir.join(format!("item_{i:02}.txt"));
            std::fs::write(&p, b"data").expect("write item");
            sources.push(p.to_string_lossy().into_owned());
        }

        let events = Arc::new(Mutex::new(Vec::<FileOpProgressEvent>::new()));
        let sink_events = Arc::clone(&events);
        let reporter = FileOpProgressReporter::new(
            77,
            FileOpKind::Delete,
            sources.len(),
            CancelToken::new(),
            Arc::new(move |ev| {
                sink_events.lock().expect("lock").push(ev);
            }),
        );
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("rt");
        let sta = StaRunner::spawn();
        rt.block_on(run_file_op_with_progress(
            FileOpKind::Delete,
            sources.clone(),
            None,
            &sta,
            Some(reporter),
        ))
        .expect("bulk delete");

        for src in &sources {
            assert!(!Path::new(src).exists(), "expected deleted: {src}");
        }
        let logged = events.lock().expect("lock");
        assert!(logged.iter().any(|e| e.phase == FileOpPhase::Preparing));
        let max_done = logged.iter().map(|e| e.processed_items).max().unwrap_or(0);
        assert!(
            max_done >= 25,
            "expected max processed >= 25, got {max_done}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bulk_delete_honors_cancel_token() {
        let dir = std::env::temp_dir().join(format!("luna_bulk_cancel_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create cancel dir");
        let file = dir.join("stay.txt");
        std::fs::write(&file, b"keep").expect("write file");
        let sources = vec![file.to_string_lossy().into_owned()];

        let token = CancelToken::new();
        token.cancel();
        let reporter =
            FileOpProgressReporter::new(88, FileOpKind::Delete, 1, token, Arc::new(|_| {}));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("rt");
        let sta = StaRunner::spawn();
        let res = rt.block_on(run_file_op_with_progress(
            FileOpKind::Delete,
            sources,
            None,
            &sta,
            Some(reporter),
        ));
        assert!(matches!(res, Err(AppError::Cancelled)));
        assert!(file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
