//! Undoing and redoing tracked file operations in batches (matching `ops_track::inverse`),
//! running each group with one `IFileOperation` while preserving partial sink progress.

use std::collections::{HashMap, HashSet};

#[path = "ops_undo_plan.rs"]
mod plan;
#[path = "ops_undo_stamp.rs"]
mod stamp;

use crate::ops::{execute_tracked_partial, flags, shell_item, win_err, OpKind, OpOutcome};
use crate::ops_track::Change;
use crate::path::to_wide_z;
use crate::CoreError;
use plan::{batch_changes, bin_info_file, plan_batches, Batch};
pub use stamp::{capture_stamps, verify_stamps, ItemStamp};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Shell::{FileOperation, IFileOperation, IShellItem};

/// Result of running an undo or redo batch: preserves partial progress on failure/abort.
#[derive(Debug)]
pub struct UndoOutcome {
    pub outcome: OpOutcome,
    /// Inverse changes that succeeded (recorded on the opposite stack).
    pub done: Vec<Change>,
    /// Original changes that failed or were skipped on cancel (returned to the same stack).
    pub remaining: Vec<Change>,
    /// First error encountered, if any.
    pub error: Option<CoreError>,
}

fn failed_batch(remaining: Vec<Change>, err: CoreError) -> UndoOutcome {
    UndoOutcome {
        outcome: OpOutcome::Done,
        done: Vec::new(),
        remaining,
        error: Some(err),
    }
}

fn record_err(slot: &mut Option<CoreError>, err: CoreError) {
    if slot.is_none() {
        *slot = Some(err);
    }
}

fn new_file_op(
    kind: OpKind,
    owner: Option<HWND>,
    interactive: bool,
    ops_created: &mut usize,
) -> Result<IFileOperation, CoreError> {
    *ops_created += 1;
    // SAFETY: Creating the in-proc copy engine on a COM-initialized thread.
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        .map_err(|e| win_err(&e, "IFileOperation"))?;
    // SAFETY: Configuring flags and owner window on our own operation object.
    unsafe {
        op.SetOperationFlags(flags(kind, interactive))
            .map_err(|e| win_err(&e, "flags"))?;
        if let Some(h) = owner {
            op.SetOwnerWindow(h).map_err(|e| win_err(&e, "owner"))?;
        }
    }
    Ok(op)
}

fn finish_op(
    op: &IFileOperation,
    queued: usize,
    err: &mut Option<CoreError>,
) -> (OpOutcome, Vec<Change>) {
    if queued == 0 {
        return (OpOutcome::Done, Vec::new());
    }
    let (res, changes) = execute_tracked_partial(op);
    match res {
        Ok(outcome) => (outcome, changes),
        Err(e) => {
            record_err(err, e);
            (OpOutcome::Done, changes)
        }
    }
}

fn run_rename(
    change: &Change,
    path: &str,
    new_name: &str,
    owner: Option<HWND>,
    interactive: bool,
    ops_created: &mut usize,
) -> UndoOutcome {
    let op = match new_file_op(OpKind::Move, owner, interactive, ops_created) {
        Ok(op) => op,
        Err(e) => return failed_batch(vec![change.clone()], e),
    };
    let mut error = None;
    let wide = to_wide_z(new_name);
    let queued = match shell_item(path).and_then(|item| {
        // SAFETY: Queueing RenameItem on our operation; `wide` outlives the call.
        unsafe { op.RenameItem(&item, PCWSTR(wide.as_ptr()), None) }.map_err(|e| win_err(&e, path))
    }) {
        Ok(()) => 1,
        Err(e) => {
            record_err(&mut error, e);
            0
        }
    };
    let (outcome, done) = finish_op(&op, queued, &mut error);
    let remaining = if done.is_empty() {
        vec![change.clone()]
    } else {
        Vec::new()
    };
    UndoOutcome {
        outcome,
        done,
        remaining,
        error,
    }
}

fn run_move_or_recycle(
    kind: OpKind,
    dest: Option<&str>,
    items: &[(Change, String)],
    owner: Option<HWND>,
    interactive: bool,
    ops_created: &mut usize,
) -> UndoOutcome {
    let orig_list = || items.iter().map(|(c, _)| c.clone()).collect();
    let dest_item = match dest.map(shell_item).transpose() {
        Ok(d) => d,
        Err(e) => return failed_batch(orig_list(), e),
    };
    let op = match new_file_op(kind, owner, interactive, ops_created) {
        Ok(op) => op,
        Err(e) => return failed_batch(orig_list(), e),
    };
    let (mut error, mut queued) = (None, 0);
    let mut queued_srcs: Vec<String> = Vec::new();
    for (orig, src) in items {
        // When undoing folder creation (`Change::Created`), never delete non-empty folders.
        if kind == OpKind::Recycle
            && matches!(orig, Change::Created { .. })
            && std::path::Path::new(src).is_dir()
            && std::fs::read_dir(src).is_ok_and(|mut d| d.next().is_some())
        {
            continue;
        }
        queued_srcs.push(src.to_lowercase());
        let res = shell_item(src).and_then(|item| {
            // SAFETY: Queueing MoveItem/DeleteItem on our live IFileOperation.
            unsafe {
                match (&dest_item, kind) {
                    (Some(d), OpKind::Move) => op.MoveItem(&item, d, PCWSTR::null(), None),
                    _ => op.DeleteItem(&item, None),
                }
            }
            .map_err(|e| win_err(&e, src))
        });
        match res {
            Ok(()) => queued += 1,
            Err(e) => record_err(&mut error, e),
        }
    }
    let (outcome, done) = finish_op(&op, queued, &mut error);
    let ok_from: HashSet<String> = done
        .iter()
        .filter_map(|c| match (kind, c) {
            (OpKind::Move, Change::Moved { from, .. }) => Some(from.to_lowercase()),
            (OpKind::Recycle, Change::Recycled { from, .. }) => Some(from.to_lowercase()),
            _ => None,
        })
        .collect();
    let remaining = items
        .iter()
        .filter(|(_, src)| {
            let low = src.to_lowercase();
            queued_srcs.contains(&low) && !ok_from.contains(&low)
        })
        .map(|(orig, _)| orig.clone())
        .collect();
    UndoOutcome {
        outcome,
        done,
        remaining,
        error,
    }
}

fn dest_folder_item(
    original: &str,
    cache: &mut HashMap<String, IShellItem>,
) -> Result<(IShellItem, String), CoreError> {
    let (dir, name) = original
        .rsplit_once('\\')
        .ok_or_else(|| CoreError::InvalidPath(original.to_owned()))?;
    let dir = if dir.len() == 2 {
        format!("{dir}\\")
    } else {
        dir.to_owned()
    };
    if let Some(cached) = cache.get(&dir) {
        return Ok((cached.clone(), name.to_owned()));
    }
    let item = shell_item(&dir)?;
    cache.insert(dir, item.clone());
    Ok((item, name.to_owned()))
}

fn run_restore(
    items: &[(Change, String, String)],
    owner: Option<HWND>,
    interactive: bool,
    ops_created: &mut usize,
) -> UndoOutcome {
    let op = match new_file_op(OpKind::Move, owner, interactive, ops_created) {
        Ok(op) => op,
        Err(e) => return failed_batch(items.iter().map(|(c, _, _)| c.clone()).collect(), e),
    };
    let (mut error, mut queued, mut cache) = (None, 0, HashMap::new());
    for (_, bin, original) in items {
        let res = (|| -> Result<(), CoreError> {
            let item = shell_item(bin)?;
            let (dest, name) = dest_folder_item(original, &mut cache)?;
            let wide = to_wide_z(&name);
            // SAFETY: Queueing MoveItem to restore from Recycle Bin; `wide` outlives the call.
            unsafe { op.MoveItem(&item, &dest, PCWSTR(wide.as_ptr()), None) }
                .map_err(|e| win_err(&e, bin))
        })();
        match res {
            Ok(()) => queued += 1,
            Err(e) => record_err(&mut error, e),
        }
    }
    let (outcome, moved) = finish_op(&op, queued, &mut error);
    let mut by_from: HashMap<String, String> = HashMap::new();
    let mut by_to: HashSet<String> = HashSet::new();
    for c in moved {
        if let Change::Moved { from, to } = c {
            by_from.insert(from.to_lowercase(), to.clone());
            by_to.insert(to.to_lowercase());
        }
    }
    let (mut done, mut remaining) = (Vec::new(), Vec::new());
    for (orig, bin, original) in items {
        if let Some(to) = by_from.get(&bin.to_lowercase()).cloned().or_else(|| {
            by_to
                .contains(&original.to_lowercase())
                .then(|| original.clone())
        }) {
            if let Some(info) = bin_info_file(bin) {
                // Without its item the info file would show a ghost entry in the bin.
                let _ = std::fs::remove_file(info);
            }
            done.push(Change::Copied { to });
        } else {
            remaining.push(orig.clone());
        }
    }
    UndoOutcome {
        outcome,
        done,
        remaining,
        error,
    }
}

fn apply_inverse_counted(
    changes: &[Change],
    owner: Option<HWND>,
    interactive: bool,
    ops_created: &mut usize,
) -> UndoOutcome {
    let (mut done, mut remaining_rev, mut error, mut outcome) =
        (Vec::new(), Vec::new(), None, OpOutcome::Done);
    let mut batches = plan_batches(changes).into_iter();
    while let Some(batch) = batches.next() {
        let out = match &batch {
            Batch::Rename {
                change,
                path,
                new_name,
            } => run_rename(change, path, new_name, owner, interactive, ops_created),
            Batch::Move { dest, items } => run_move_or_recycle(
                OpKind::Move,
                Some(dest),
                items,
                owner,
                interactive,
                ops_created,
            ),
            Batch::Recycle { items } => run_move_or_recycle(
                OpKind::Recycle,
                None,
                items,
                owner,
                interactive,
                ops_created,
            ),
            Batch::Restore { items } => run_restore(items, owner, interactive, ops_created),
        };
        done.extend(out.done);
        remaining_rev.extend(out.remaining);
        if let Some(e) = out.error {
            record_err(&mut error, e);
        }
        if out.outcome == OpOutcome::Aborted {
            for skipped in batches {
                remaining_rev.extend(batch_changes(&skipped));
            }
            outcome = OpOutcome::Aborted;
            break;
        }
    }
    remaining_rev.reverse();
    UndoOutcome {
        outcome,
        done,
        remaining: remaining_rev,
        error,
    }
}

/// Runs batched inverse operations matching `ops_track::inverse()`, keeping partial sink progress.
pub fn apply_inverse(changes: &[Change], owner: Option<HWND>, interactive: bool) -> UndoOutcome {
    let mut ops_created = 0;
    apply_inverse_counted(changes, owner, interactive, &mut ops_created)
}

/// Verifies `stamps` before executing inverse steps; rejects externally modified/deleted targets.
pub fn apply_inverse_checked(
    changes: &[Change],
    stamps: &[ItemStamp],
    owner: Option<HWND>,
    interactive: bool,
) -> Result<(UndoOutcome, Vec<ItemStamp>), String> {
    verify_stamps(changes, stamps)?;
    let out = apply_inverse(changes, owner, interactive);
    let next_stamps = capture_stamps(&out.done);
    Ok((out, next_stamps))
}

#[cfg(test)]
#[path = "ops_undo_tests.rs"]
mod tests;
