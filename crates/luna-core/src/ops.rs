//! File operations through the Windows copy engine (`IFileOperation`): the same progress,
//! conflict and confirmation dialogs as Explorer, Recycle Bin support, and Explorer's undo.
//!
//! [`perform`] blocks and must run on a COM STA thread (never the UI thread for big copies).

use crate::ops_track::{Change, Sink};
pub use crate::ops_undo::{
    apply_inverse, apply_inverse_checked, capture_stamps, ItemStamp, UndoOutcome,
};
use crate::path::to_wide_z;

#[path = "ops_conflict.rs"]
mod conflict;
#[path = "ops_group.rs"]
mod group;
use crate::CoreError;
pub use conflict::{
    number_collision_name, numbered_name, perform_with_conflicts, ConflictChoice, ConflictInfo,
};
pub use group::{create_folder_with_selection, new_file};
use windows::core::{HRESULT, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Shell::IFileOperationProgressSink;
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName, FILEOPERATION_FLAGS,
    FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_RENAMEONCOLLISION,
    FOF_SILENT,
};

/// `COPYENGINE_E_USER_CANCELLED`: the user pressed Cancel in a copy-engine dialog.
const USER_CANCELLED: HRESULT = HRESULT(0x8027_0000_u32 as i32);
/// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`.
const ERROR_CANCELLED: HRESULT = HRESULT(0x8007_04C7_u32 as i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    Copy,
    Move,
    /// Delete to the Recycle Bin (undoable).
    Recycle,
    /// Permanent delete. Windows asks for confirmation when `interactive`.
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpRequest {
    pub kind: OpKind,
    pub sources: Vec<String>,
    /// Destination folder for copy/move.
    pub dest: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpOutcome {
    Done,
    Aborted,
}

/// Flags: interactive mode keeps Windows' progress and conflict dialogs, while returning
/// access/permission errors cleanly to Luna (`FOF_NOERRORUI`) so our UAC prompt can handle them.
pub(crate) fn flags(kind: OpKind, interactive: bool) -> FILEOPERATION_FLAGS {
    let mut f = if interactive {
        (FOF_ALLOWUNDO | FOF_NOERRORUI).0
    } else {
        (FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0
    };
    match kind {
        OpKind::Recycle => f |= FOF_ALLOWUNDO.0 | FOFX_RECYCLEONDELETE.0,
        OpKind::Copy | OpKind::Move if !interactive => f |= FOF_RENAMEONCOLLISION.0,
        _ => {}
    }
    if interactive && crate::task_ops::has_active_hook() {
        f |= FOF_SILENT.0;
    }
    FILEOPERATION_FLAGS(f)
}

pub(crate) fn shell_item(path: &str) -> Result<IShellItem, CoreError> {
    let wide = to_wide_z(path);
    // SAFETY: `wide` is a NUL-terminated path; no bind context.
    unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }.map_err(|e| {
        CoreError::Win32 {
            code: e.code().0 as u32,
            path: path.to_owned(),
        }
    })
}

pub(crate) fn win_err(e: &windows::core::Error, what: &str) -> CoreError {
    CoreError::Win32 {
        code: e.code().0 as u32,
        path: what.to_owned(),
    }
}

/// An outcome plus what the copy engine reported changing.
pub type Tracked = (OpOutcome, Vec<Change>);

/// Runs `req`. `owner` parents the progress/confirmation dialogs.
pub fn perform(
    req: &OpRequest,
    owner: Option<HWND>,
    interactive: bool,
) -> Result<OpOutcome, CoreError> {
    perform_tracked(req, owner, interactive).map(|t| t.0)
}

/// [`perform`], also returning the changes (for undo).
pub fn perform_tracked(
    req: &OpRequest,
    owner: Option<HWND>,
    interactive: bool,
) -> Result<Tracked, CoreError> {
    if req.sources.is_empty() {
        return Ok((OpOutcome::Done, Vec::new()));
    }
    // SAFETY: Creating the in-proc copy engine on a COM-initialized thread.
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        .map_err(|e| win_err(&e, "IFileOperation"))?;
    // SAFETY: Configuring our own operation object.
    unsafe {
        op.SetOperationFlags(flags(req.kind, interactive))
            .map_err(|e| win_err(&e, "flags"))?;
        if let Some(h) = owner {
            op.SetOwnerWindow(h).map_err(|e| win_err(&e, "owner"))?;
        }
    }
    let dest = match (&req.kind, &req.dest) {
        (OpKind::Copy | OpKind::Move, Some(d)) => Some(shell_item(d)?),
        (OpKind::Copy | OpKind::Move, None) => {
            return Err(CoreError::InvalidPath("missing destination".into()))
        }
        _ => None,
    };
    for src in &req.sources {
        let item = shell_item(src)?;
        // SAFETY: Queueing work on our operation with live shell items.
        let queued = unsafe {
            match (req.kind, &dest) {
                (OpKind::Copy, Some(d)) => op.CopyItem(&item, d, PCWSTR::null(), None),
                (OpKind::Move, Some(d)) => op.MoveItem(&item, d, PCWSTR::null(), None),
                _ => op.DeleteItem(&item, None),
            }
        };
        queued.map_err(|e| win_err(&e, src))?;
    }
    execute_tracked(&op)
}

/// Runs `op` with a progress sink attached and returns both its outcome/error and any
/// changes the sink already observed (so failed or aborted batches keep partial progress).
pub(crate) fn execute_tracked_partial(
    op: &IFileOperation,
) -> (Result<OpOutcome, CoreError>, Vec<Change>) {
    let sink = windows_core::ComObject::new(Sink::new());
    let iface: IFileOperationProgressSink = sink.to_interface();
    // SAFETY: Attaching our sink to our own operation; detached below.
    let cookie = unsafe { op.Advise(&iface) }.ok();
    let mut result = execute(op);
    if let Some(c) = cookie {
        // SAFETY: Detaching the sink attached above.
        let _ = unsafe { op.Unadvise(c) };
    }
    if sink.access_denied.get() && !matches!(result, Ok(OpOutcome::Done)) {
        result = Err(CoreError::AccessDenied("Access denied".into()));
    }
    let changes = sink.changes.borrow().clone();
    (result, changes)
}

/// Runs `op` with a progress sink attached and returns what it changed.
pub(crate) fn execute_tracked(op: &IFileOperation) -> Result<Tracked, CoreError> {
    let (result, changes) = execute_tracked_partial(op);
    result.map(|o| (o, changes))
}

/// Runs the queued work of `op` and reports whether anything was cancelled.
pub(crate) fn execute(op: &IFileOperation) -> Result<OpOutcome, CoreError> {
    // SAFETY: Executes the queued operations synchronously on this thread.
    match unsafe { op.PerformOperations() } {
        Ok(()) => {}
        Err(e) if e.code() == USER_CANCELLED || e.code() == ERROR_CANCELLED => {
            return Ok(OpOutcome::Aborted)
        }
        Err(e) => return Err(win_err(&e, "file operation")),
    }
    // SAFETY: Reading the result flag of the finished operation.
    let aborted = unsafe { op.GetAnyOperationsAborted() }
        .map(|b| b.as_bool())
        .unwrap_or(false);
    Ok(if aborted {
        OpOutcome::Aborted
    } else {
        OpOutcome::Done
    })
}

/// Renames `path` to `new_name` (same folder) through the copy engine, so Explorer's undo,
/// conflict and error dialogs apply. Same threading rules as [`perform`].
pub fn rename(
    path: &str,
    new_name: &str,
    owner: Option<HWND>,
    interactive: bool,
) -> Result<OpOutcome, CoreError> {
    rename_tracked(path, new_name, owner, interactive).map(|t| t.0)
}

/// [`rename`], also returning the change (for undo).
pub fn rename_tracked(
    path: &str,
    new_name: &str,
    owner: Option<HWND>,
    interactive: bool,
) -> Result<Tracked, CoreError> {
    // SAFETY: Creating the in-proc copy engine on a COM-initialized thread.
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        .map_err(|e| win_err(&e, "IFileOperation"))?;
    let item = shell_item(path)?;
    let wide = to_wide_z(new_name);
    // SAFETY: Configuring and queueing on our own operation; `wide` outlives the calls.
    unsafe {
        op.SetOperationFlags(flags(OpKind::Move, interactive))
            .map_err(|e| win_err(&e, "flags"))?;
        if let Some(h) = owner {
            op.SetOwnerWindow(h).map_err(|e| win_err(&e, "owner"))?;
        }
        op.RenameItem(&item, PCWSTR(wide.as_ptr()), None)
            .map_err(|e| win_err(&e, path))?;
    }
    execute_tracked(&op)
}

/// Checks a file name typed by the user and returns it trimmed the way Windows stores it
/// (no trailing spaces or dots). `Err` holds a message for the status bar.
pub fn validate_name(name: &str) -> Result<String, &'static str> {
    let trimmed = name.trim().trim_end_matches(['.', ' ']).to_owned();
    if trimmed.is_empty() {
        return Err("A file name can't be empty");
    }
    if trimmed
        .chars()
        .any(|c| r#"\/:*?"<>|"#.contains(c) || c.is_control())
    {
        return Err(r#"A file name can't contain \ / : * ? " < > |"#);
    }
    let stem = trimmed.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        return Err("That name is reserved by Windows");
    }
    Ok(trimmed)
}

/// Creates "New folder", "New folder (2)", … in `dir` and returns the created name.
pub fn new_folder(dir: &str) -> Result<String, CoreError> {
    for n in 1..1000u32 {
        let name = if n == 1 {
            "New folder".to_owned()
        } else {
            format!("New folder ({n})")
        };
        let full = crate::path::join(dir, &name);
        match std::fs::create_dir(&full) {
            Ok(()) => return Ok(name),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(CoreError::from_win32(
                    e.raw_os_error().unwrap_or(0) as u32,
                    dir,
                ))
            }
        }
    }
    Err(CoreError::InvalidPath(dir.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::{new_folder, perform, rename, validate_name, OpKind, OpOutcome, OpRequest};
    use std::fs;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    fn com() {
        // SAFETY: Each test thread initializes its own STA.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    }

    fn s(p: &std::path::Path) -> String {
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn copy_move_and_permanent_delete_inside_temp_dirs() {
        com();
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let file = src.path().join("tệp.txt");
        fs::write(&file, b"luna").unwrap();
        let copy = OpRequest {
            kind: OpKind::Copy,
            sources: vec![s(&file)],
            dest: Some(s(dst.path())),
        };
        assert_eq!(perform(&copy, None, false).unwrap(), OpOutcome::Done);
        assert_eq!(fs::read(dst.path().join("tệp.txt")).unwrap(), b"luna");
        // A second copy must not overwrite: RENAMEONCOLLISION creates a new name.
        perform(&copy, None, false).unwrap();
        assert_eq!(fs::read_dir(dst.path()).unwrap().count(), 2);
        let mv = OpRequest {
            kind: OpKind::Move,
            sources: vec![s(&file)],
            dest: Some(s(dst.path())),
        };
        perform(&mv, None, false).unwrap();
        assert!(!file.exists());
        let all: Vec<String> = fs::read_dir(dst.path())
            .unwrap()
            .map(|e| s(&e.unwrap().path()))
            .collect();
        let del = OpRequest {
            kind: OpKind::Delete,
            sources: all,
            dest: None,
        };
        perform(&del, None, false).unwrap();
        assert_eq!(fs::read_dir(dst.path()).unwrap().count(), 0);
    }

    #[test]
    fn copy_without_destination_is_rejected() {
        com();
        let req = OpRequest {
            kind: OpKind::Copy,
            sources: vec!["C:\\x".into()],
            dest: None,
        };
        assert!(perform(&req, None, false).is_err());
        let empty = OpRequest {
            kind: OpKind::Delete,
            sources: vec![],
            dest: None,
        };
        assert_eq!(perform(&empty, None, false).unwrap(), OpOutcome::Done);
    }

    #[test]
    fn new_folder_picks_unique_names() {
        let dir = tempfile::tempdir().unwrap();
        let d = s(dir.path());
        assert_eq!(new_folder(&d).unwrap(), "New folder");
        assert_eq!(new_folder(&d).unwrap(), "New folder (2)");
        assert!(dir.path().join("New folder (2)").is_dir());
    }

    #[test]
    fn validates_typed_names() {
        assert_eq!(validate_name("  report.txt.. ").unwrap(), "report.txt");
        assert!(validate_name("   ").is_err());
        assert!(validate_name("a/b").is_err());
        assert!(validate_name("what?").is_err());
        assert!(validate_name("con.txt").is_err());
        assert!(validate_name("COM1").is_err());
        assert_eq!(validate_name("Console.md").unwrap(), "Console.md");
        assert_eq!(validate_name("tệp mới").unwrap(), "tệp mới");
    }

    #[test]
    fn renames_inside_a_temp_dir() {
        com();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("old.txt");
        fs::write(&file, b"x").unwrap();
        assert_eq!(
            rename(&s(&file), "mới.txt", None, false).unwrap(),
            OpOutcome::Done
        );
        assert!(!file.exists());
        assert_eq!(fs::read(dir.path().join("mới.txt")).unwrap(), b"x");
    }
}
