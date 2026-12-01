//! Undoing and redoing tracked file operations, including restoring items from the Recycle Bin.

use crate::ops::{
    execute, flags, perform_tracked, rename_tracked, shell_item, win_err, OpKind, OpOutcome,
    OpRequest, Tracked,
};
use crate::ops_track::{inverse, Change, Inverse};
use crate::path::to_wide_z;
use crate::CoreError;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Shell::{FileOperation, IFileOperation};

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

/// The Recycle Bin's info file for a recycled item: `$Rxxxx.ext` -> `$Ixxxx.ext`.
fn bin_info_file(bin: &str) -> Option<String> {
    let (dir, name) = bin.rsplit_once('\\')?;
    let rest = name.strip_prefix("$R")?;
    Some(format!("{dir}\\$I{rest}"))
}

/// Puts a recycled item (`$R…` file in `$Recycle.Bin`) back at `original`, the way the bin
/// restores: move it home under its old name, then drop its `$I…` info file.
fn restore(
    bin: &str,
    original: &str,
    owner: Option<HWND>,
    interactive: bool,
) -> Result<OpOutcome, CoreError> {
    let (dir, name) = original
        .rsplit_once('\\')
        .ok_or_else(|| CoreError::InvalidPath(original.to_owned()))?;
    let dir = if dir.len() == 2 {
        format!("{dir}\\")
    } else {
        dir.to_owned()
    };
    // SAFETY: Creating the in-proc copy engine on a COM-initialized thread.
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        .map_err(|e| win_err(&e, "IFileOperation"))?;
    let (item, dest) = (shell_item(bin)?, shell_item(&dir)?);
    let wide = to_wide_z(name);
    // SAFETY: Configuring and queueing on our own operation; `wide` outlives the calls.
    unsafe {
        op.SetOperationFlags(flags(OpKind::Move, interactive))
            .map_err(|e| win_err(&e, "flags"))?;
        if let Some(h) = owner {
            op.SetOwnerWindow(h).map_err(|e| win_err(&e, "owner"))?;
        }
        op.MoveItem(&item, &dest, PCWSTR(wide.as_ptr()), None)
            .map_err(|e| win_err(&e, bin))?;
    }
    let outcome = execute(&op)?;
    if outcome == OpOutcome::Done {
        if let Some(info) = bin_info_file(bin) {
            // Without its item the info file would show a ghost entry in the bin.
            let _ = std::fs::remove_file(info);
        }
    }
    Ok(outcome)
}

fn apply_step(
    step: &Inverse,
    owner: Option<HWND>,
    interactive: bool,
) -> Result<Tracked, CoreError> {
    match step {
        Inverse::Rename { path, new_name } => rename_tracked(path, new_name, owner, interactive),
        Inverse::Move { sources, dest } => {
            let req = OpRequest {
                kind: OpKind::Move,
                sources: sources.clone(),
                dest: Some(dest.clone()),
            };
            perform_tracked(&req, owner, interactive)
        }
        Inverse::Recycle { paths } => {
            let req = OpRequest {
                kind: OpKind::Recycle,
                sources: paths.clone(),
                dest: None,
            };
            perform_tracked(&req, owner, interactive)
        }
        Inverse::Restore { items } => {
            let mut restored = Vec::new();
            let mut outcome = OpOutcome::Done;
            for (bin, from) in items {
                outcome = restore(bin, from, owner, interactive)?;
                if outcome != OpOutcome::Done {
                    break;
                }
                // Restored items are undone (redo) by deleting them again.
                restored.push(Change::Copied { to: from.clone() });
            }
            Ok((outcome, restored))
        }
    }
}

/// Runs the steps that undo (or redo) `changes` item-by-item, keeping partial progress on failure.
pub fn apply_inverse(changes: &[Change], owner: Option<HWND>, interactive: bool) -> UndoOutcome {
    let mut done = Vec::new();
    let mut remaining_rev = Vec::new();
    let mut error = None;
    let mut outcome = OpOutcome::Done;
    let mut iter = changes.iter().rev();
    while let Some(c) = iter.next() {
        let steps = inverse(std::slice::from_ref(c));
        let Some(step) = steps.first() else {
            continue;
        };
        match apply_step(step, owner, interactive) {
            Ok((OpOutcome::Done, ch)) => done.extend(ch),
            Ok((OpOutcome::Aborted, ch)) => {
                done.extend(ch);
                remaining_rev.push(c.clone());
                remaining_rev.extend(iter.cloned());
                outcome = OpOutcome::Aborted;
                break;
            }
            Err(e) => {
                if error.is_none() {
                    error = Some(e);
                }
                remaining_rev.push(c.clone());
            }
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

#[cfg(test)]
mod tests {
    use super::{apply_inverse, bin_info_file};
    use crate::ops::{perform_tracked, rename_tracked, OpKind, OpOutcome, OpRequest};
    use crate::ops_track::Change;
    use std::fs;
    use std::path::Path;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    #[test]
    fn maps_recycle_bin_data_file_to_info_file() {
        assert_eq!(
            bin_info_file(r"D:\$Recycle.Bin\S-1-5-21-1\$RABC123.txt").as_deref(),
            Some(r"D:\$Recycle.Bin\S-1-5-21-1\$IABC123.txt")
        );
        assert_eq!(bin_info_file(r"D:\$Recycle.Bin\S-1-5-21-1\other.txt"), None);
        assert_eq!(bin_info_file("no-backslash"), None);
    }

    fn com() {
        // SAFETY: Each test thread initializes its own STA.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    }

    fn s(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn tracked_changes_undo_and_redo() {
        com();
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();
        let a = dir.path().join("luna-undo-a.txt");
        fs::write(&a, "a").unwrap();
        // Rename, then undo it.
        let (_, ch) = rename_tracked(&s(&a), "luna-undo-b.txt", None, false).unwrap();
        let b = dir.path().join("luna-undo-b.txt");
        assert_eq!(
            ch,
            vec![Change::Renamed {
                from: s(&a),
                to: s(&b)
            }]
        );
        let redo = apply_inverse(&ch, None, false);
        assert!(redo.error.is_none() && redo.remaining.is_empty());
        assert!(a.exists() && !b.exists(), "rename undone");
        let back = apply_inverse(&redo.done, None, false);
        assert!(back.error.is_none() && b.exists(), "and redone");
        // Move into `sub`, then undo.
        let req = OpRequest {
            kind: OpKind::Move,
            sources: vec![s(&b)],
            dest: Some(s(&sub)),
        };
        let (_, ch) = perform_tracked(&req, None, false).unwrap();
        assert!(matches!(&ch[..], [Change::Moved { .. }]));
        let mv = apply_inverse(&ch, None, false);
        assert!(mv.error.is_none() && b.exists(), "move undone");
        // Recycle, then restore from the Recycle Bin.
        let req = OpRequest {
            kind: OpKind::Recycle,
            sources: vec![s(&b)],
            dest: None,
        };
        let (_, ch) = perform_tracked(&req, None, false).unwrap();
        assert!(!b.exists());
        assert!(
            matches!(&ch[..], [Change::Recycled { .. }]),
            "expected recycled change, got {ch:?}"
        );
        if let [Change::Recycled { bin, .. }] = &ch[..] {
            let info = bin_info_file(bin);
            let out = apply_inverse(&ch, None, false);
            assert_eq!(out.outcome, OpOutcome::Done);
            assert!(
                out.error.is_none() && b.exists(),
                "restored from Recycle Bin"
            );
            if let Some(i) = info {
                assert!(
                    !Path::new(&i).exists(),
                    "ghost $I info file should be removed: {i}"
                );
            }
        }
        fs::remove_file(&b).ok();
    }

    #[test]
    fn partial_undo_keeps_missing_item_in_remaining() {
        com();
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();
        let f1 = dir.path().join("f1.txt");
        let f2 = dir.path().join("f2.txt");
        fs::write(&f1, "1").unwrap();
        fs::write(&f2, "2").unwrap();
        let req = OpRequest {
            kind: OpKind::Move,
            sources: vec![s(&f1), s(&f2)],
            dest: Some(s(&sub)),
        };
        let (_, ch) = perform_tracked(&req, None, false).unwrap();
        assert_eq!(ch.len(), 2);
        // Remove the second moved file manually before Undo.
        fs::remove_file(sub.join("f2.txt")).unwrap();
        let out = apply_inverse(&ch, None, false);
        assert!(out.error.is_some());
        assert!(f1.exists(), "first file should still be moved back");
        assert_eq!(out.done.len(), 1);
        assert_eq!(out.remaining.len(), 1);
    }
}
