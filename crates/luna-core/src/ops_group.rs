//! Compound workspace helpers: creating files and grouping selections into a new folder.

use std::fs::OpenOptions;

use super::{new_folder, perform_tracked, OpKind, OpOutcome, OpRequest, Tracked};
use crate::ops_track::Change;
use crate::path::join;
use crate::CoreError;
use windows::Win32::Foundation::HWND;

/// Creates `"New file.txt"`, `"New file (2).txt"`, ... in `dir` and returns the created name.
pub fn new_file(dir: &str) -> Result<String, CoreError> {
    for n in 1..1000u32 {
        let name = if n == 1 {
            "New file.txt".to_owned()
        } else {
            format!("New file ({n}).txt")
        };
        let full = join(dir, &name);
        match OpenOptions::new().write(true).create_new(true).open(&full) {
            Ok(_) => return Ok(name),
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

/// Creates a new numbered folder inside `dir`, moves `sources` into it, and returns
/// `(folder_name, (outcome, combined_changes))` so Undo reverses both moves and empty folder.
pub fn create_folder_with_selection(
    dir: &str,
    sources: &[String],
    owner: Option<HWND>,
    interactive: bool,
) -> Result<(String, Tracked), CoreError> {
    if sources.is_empty() {
        return Err(CoreError::InvalidPath("No items selected".into()));
    }
    let name = new_folder(dir)?;
    let folder = join(dir, &name);
    let req = OpRequest {
        kind: OpKind::Move,
        sources: sources.to_vec(),
        dest: Some(folder.clone()),
    };
    match perform_tracked(&req, owner, interactive) {
        Ok((OpOutcome::Aborted, moved)) if moved.is_empty() => {
            let _ = std::fs::remove_dir(&folder);
            Ok((name, (OpOutcome::Aborted, Vec::new())))
        }
        Ok((outcome, moved)) => {
            let mut changes = Vec::with_capacity(1 + moved.len());
            changes.push(Change::Created { path: folder });
            changes.extend(moved);
            Ok((name, (outcome, changes)))
        }
        Err(e) => {
            let _ = std::fs::remove_dir(&folder);
            Err(e)
        }
    }
}
