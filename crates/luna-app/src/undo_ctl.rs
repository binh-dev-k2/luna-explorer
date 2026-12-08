//! Undo / redo (Ctrl+Z, Ctrl+Y) plus compound create-file and group-into-folder actions.

use super::*;
use luna_core::ops::{self, ItemStamp, OpOutcome, Tracked, UndoOutcome};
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct UndoEntry {
    label: &'static str,
    changes: Vec<Change>,
    stamps: Vec<ItemStamp>,
}

#[derive(Default)]
pub(super) struct UndoStack {
    undo: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
}

fn push(stack: &mut Vec<UndoEntry>, entry: UndoEntry) {
    stack.push(entry);
    if stack.len() > LIMIT {
        stack.remove(0);
    }
}

impl UndoStack {
    /// Something new happened: it can be undone, and the redo history is no longer valid.
    #[cfg(test)]
    pub fn record(&mut self, changes: Vec<Change>) {
        let label = describe(&changes).0;
        self.record_labeled(label, changes);
    }

    #[cfg(test)]
    pub fn record_labeled(&mut self, label: &'static str, changes: Vec<Change>) {
        self.record_with_stamps(label, changes, Vec::new());
    }

    /// Records a change list with an explicit label and target modification stamps.
    pub fn record_with_stamps(
        &mut self,
        label: &'static str,
        changes: Vec<Change>,
        stamps: Vec<ItemStamp>,
    ) {
        if !changes.is_empty() {
            push(
                &mut self.undo,
                UndoEntry {
                    label,
                    changes,
                    stamps,
                },
            );
            self.redo.clear();
        }
    }

    /// Files the outcome of an undo/redo job onto the stacks and returns the status message.
    pub fn apply_outcome_checked(
        &mut self,
        job: Job,
        label: &'static str,
        out: UndoOutcome,
        next_stamps: Vec<ItemStamp>,
    ) -> Option<String> {
        let (same, opposite) = match job {
            Job::Undo => (&mut self.undo, &mut self.redo),
            Job::Redo => (&mut self.redo, &mut self.undo),
        };
        if !out.remaining.is_empty() {
            push(
                same,
                UndoEntry {
                    label,
                    changes: out.remaining,
                    stamps: Vec::new(),
                },
            );
        }
        let n = out.done.len();
        if !out.done.is_empty() {
            push(
                opposite,
                UndoEntry {
                    label,
                    changes: out.done,
                    stamps: next_stamps,
                },
            );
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
            Job::Undo => crate::i18n::undid(label, n),
            Job::Redo => crate::i18n::redid(label, n),
        })
    }

    #[allow(dead_code)]
    pub fn apply_outcome(
        &mut self,
        job: Job,
        label: &'static str,
        out: UndoOutcome,
    ) -> Option<String> {
        self.apply_outcome_checked(job, label, out, Vec::new())
    }
}

impl App {
    /// Ctrl+Z.
    pub(super) fn undo(&mut self) {
        match self.undo_stack.undo.pop() {
            Some(entry) => self.run_inverse(entry, Job::Undo),
            None => self.flash = Some(crate::i18n::ts("Nothing to undo").to_owned()),
        }
        self.dirty_status = true;
    }

    /// Ctrl+Y / Ctrl+Shift+Z.
    pub(super) fn redo(&mut self) {
        match self.undo_stack.redo.pop() {
            Some(entry) => self.run_inverse(entry, Job::Redo),
            None => self.flash = Some(crate::i18n::ts("Nothing to redo").to_owned()),
        }
        self.dirty_status = true;
    }

    fn run_inverse(&mut self, entry: UndoEntry, job: Job) {
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: The copy engine requires an STA; this thread owns its COM lifetime.
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let owner = HWND(hwnd as *mut c_void);
            let outcome =
                ops::apply_inverse_checked(&entry.changes, &entry.stamps, Some(owner), true);
            let _ = tx.send(OpResult::Inverse {
                job,
                label: entry.label,
                outcome,
            });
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
        label: Option<&'static str>,
        stamps: Vec<ItemStamp>,
    ) -> Option<String> {
        match result {
            Ok((outcome, changes)) => {
                let effective = label.unwrap_or_else(|| describe(&changes).0);
                self.undo_stack
                    .record_with_stamps(effective, changes, stamps);
                (outcome == OpOutcome::Aborted).then(|| crate::i18n::ts("Cancelled").to_owned())
            }
            Err(e) => Some(e.to_string()),
        }
    }

    pub(super) fn create_folder(&mut self) {
        if self.is_home() || self.is_recycle() || self.guard_zip_writable() {
            return;
        }
        if self.is_mtp_view() {
            self.mtp_create_folder();
            return;
        }
        match ops::new_folder(&self.model.path) {
            Ok(name) => {
                let p = path::join(&self.model.path, &name);
                let changes = vec![Change::Created { path: p }];
                let stamps = ops::capture_stamps(&changes);
                self.undo_stack
                    .record_with_stamps("new folder", changes, stamps);
                self.edit.rename_when_listed = Some(name.clone());
                self.reload(Some(name));
                let cur_dir = self.model.path.clone();
                self.refresh_non_notifying_dirs(std::slice::from_ref(&cur_dir));
            }
            Err(e) => {
                self.flash = Some(e.to_string());
                self.dirty_chrome = true;
            }
        }
    }

    pub(super) fn create_file(&mut self) {
        if self.is_home() || self.is_recycle() || self.guard_zip_writable() || self.is_mtp_view() {
            return;
        }
        match ops::new_file(&self.model.path) {
            Ok(name) => {
                let p = path::join(&self.model.path, &name);
                let changes = vec![Change::Created { path: p }];
                let stamps = ops::capture_stamps(&changes);
                self.undo_stack
                    .record_with_stamps("new file", changes, stamps);
                self.edit.rename_when_listed = Some(name.clone());
                self.reload(Some(name));
                let cur_dir = self.model.path.clone();
                self.refresh_non_notifying_dirs(std::slice::from_ref(&cur_dir));
            }
            Err(e) => {
                self.flash = Some(e.to_string());
                self.dirty_chrome = true;
            }
        }
    }

    pub(super) fn create_folder_with_selection(&mut self) {
        if self.is_home() || self.is_recycle() || self.guard_zip_writable() || self.is_mtp_view() {
            return;
        }
        let sources = self.selected_paths();
        if sources.is_empty() {
            return;
        }
        let dir = self.model.path.clone();
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: Worker owns its STA apartment for `IFileOperation::MoveItem`.
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let owner = HWND(hwnd as *mut c_void);
            let msg = match ops::create_folder_with_selection(&dir, &sources, Some(owner), true) {
                Ok((name, (outcome, changes))) => {
                    let stamps = ops::capture_stamps(&changes);
                    let rename_new = (!changes.is_empty()).then_some(name);
                    OpResult::Normal {
                        label: Some("new folder with selection"),
                        result: Ok((outcome, changes)),
                        stamps,
                        select: rename_new.clone(),
                        start_rename: rename_new,
                    }
                }
                Err(e) => OpResult::Normal {
                    label: None,
                    result: Err(e),
                    stamps: Vec::new(),
                    select: None,
                    start_rename: None,
                },
            };
            let _ = tx.send(msg);
            if init.is_ok() {
                // SAFETY: Balances CoInitializeEx above.
                unsafe { CoUninitialize() };
            }
            // SAFETY: Wakes UI thread when grouping completes.
            let _ = unsafe { PostMessageW(Some(owner), WM_OPDONE, WPARAM(0), LPARAM(0)) };
        });
    }
}

#[cfg(test)]
#[path = "undo_ctl_tests.rs"]
mod tests;
