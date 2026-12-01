//! Undo / redo (Ctrl+Z, Ctrl+Y) for what Luna did: rename, move, copy, delete to the Recycle
//! Bin and new folders. Each entry is the list of changes the copy engine reported; undoing
//! runs their inverse, whose own changes become the redo entry (and the other way round).

use super::*;
use luna_core::ops::{self, OpOutcome, Tracked, UndoOutcome};
use luna_core::ops_track::{describe, Change};
use luna_core::CoreError;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

/// Entries kept on each stack.
const LIMIT: usize = 50;

/// Which stack a finished operation's changes go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    Undo,
    Redo,
}

#[derive(Default)]
pub(super) struct UndoStack {
    undo: Vec<Vec<Change>>,
    redo: Vec<Vec<Change>>,
}

fn push(stack: &mut Vec<Vec<Change>>, changes: Vec<Change>) {
    stack.push(changes);
    if stack.len() > LIMIT {
        stack.remove(0);
    }
}

impl UndoStack {
    /// Something new happened: it can be undone, and the redo history is no longer valid.
    pub fn record(&mut self, changes: Vec<Change>) {
        if !changes.is_empty() {
            push(&mut self.undo, changes);
            self.redo.clear();
        }
    }

    /// Files the outcome of an undo/redo job onto the stacks and returns the status message.
    pub fn apply_outcome(&mut self, job: Job, out: UndoOutcome) -> Option<String> {
        let (same, opposite) = match job {
            Job::Undo => (&mut self.undo, &mut self.redo),
            Job::Redo => (&mut self.redo, &mut self.undo),
        };
        if !out.remaining.is_empty() {
            push(same, out.remaining);
        }
        let done = out.done;
        let (kind, n) = describe(&done);
        if !done.is_empty() {
            push(opposite, done);
        }
        if let Some(e) = out.error {
            return Some(e.to_string());
        }
        if out.outcome == OpOutcome::Aborted {
            return Some(crate::i18n::ts("Cancelled").to_owned());
        }
        if n == 0 {
            return None;
        }
        Some(match job {
            Job::Undo => crate::i18n::undid(kind, n),
            Job::Redo => crate::i18n::redid(kind, n),
        })
    }
}

impl App {
    /// Ctrl+Z.
    pub(super) fn undo(&mut self) {
        match self.undo_stack.undo.pop() {
            Some(changes) => self.run_inverse(changes, Job::Undo),
            None => self.flash = Some(crate::i18n::ts("Nothing to undo").to_owned()),
        }
        self.dirty_status = true;
    }

    /// Ctrl+Y / Ctrl+Shift+Z.
    pub(super) fn redo(&mut self) {
        match self.undo_stack.redo.pop() {
            Some(changes) => self.run_inverse(changes, Job::Redo),
            None => self.flash = Some(crate::i18n::ts("Nothing to redo").to_owned()),
        }
        self.dirty_status = true;
    }

    fn run_inverse(&mut self, changes: Vec<Change>, job: Job) {
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: The copy engine requires an STA; this thread owns its COM lifetime.
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let owner = HWND(hwnd as *mut c_void);
            let outcome = ops::apply_inverse(&changes, Some(owner), true);
            // A closed receiver only means the window is gone.
            let _ = tx.send(OpResult::Inverse { job, outcome });
            if init.is_ok() {
                // SAFETY: Balances the successful CoInitializeEx above.
                unsafe { CoUninitialize() };
            }
            // SAFETY: Posting to our window from the worker.
            let _ = unsafe { PostMessageW(Some(owner), WM_OPDONE, WPARAM(0), LPARAM(0)) };
        });
    }

    /// Records the changes of a finished normal operation; returns the status message, if any.
    pub(super) fn record_normal(
        &mut self,
        result: std::result::Result<Tracked, CoreError>,
    ) -> Option<String> {
        match result {
            Ok((outcome, changes)) => {
                self.undo_stack.record(changes);
                (outcome == OpOutcome::Aborted).then(|| crate::i18n::ts("Cancelled").to_owned())
            }
            Err(e) => Some(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Job, UndoStack};
    use luna_core::ops::{self, OpKind, OpRequest};
    use std::fs;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    #[test]
    fn partial_undo_keeps_one_entry_in_history() {
        // SAFETY: Test thread initializes its own STA for copy-engine calls.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();
        let f1 = dir.path().join("one.txt");
        let f2 = dir.path().join("two.txt");
        fs::write(&f1, "1").unwrap();
        fs::write(&f2, "2").unwrap();
        let s = |p: &std::path::Path| p.to_string_lossy().into_owned();
        let req = OpRequest {
            kind: OpKind::Move,
            sources: vec![s(&f1), s(&f2)],
            dest: Some(s(&sub)),
        };
        let (_, changes) = ops::perform_tracked(&req, None, false).unwrap();
        let mut stack = UndoStack::default();
        stack.record(changes);
        // Delete the second file before Undo so only the first can be undone.
        fs::remove_file(sub.join("two.txt")).unwrap();
        let pending = stack.undo.pop().unwrap();
        let out = ops::apply_inverse(&pending, None, false);
        let msg = stack.apply_outcome(Job::Undo, out);
        assert!(msg.is_some());
        assert_eq!(stack.undo.len(), 1);
        assert_eq!(stack.undo[0].len(), 1, "missing file stays in Undo");
        assert_eq!(stack.redo.len(), 1);
        assert_eq!(stack.redo[0].len(), 1, "restored file moves to Redo");
        assert!(f1.exists());
    }
}
