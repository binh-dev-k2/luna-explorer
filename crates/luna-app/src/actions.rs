//! File actions (delete, copy/cut/paste, new folder, copy path) and reload-in-place.
//!
//! Copy-engine work runs on its own COM STA thread so the UI never blocks; Windows shows its
//! own progress, conflict and confirmation dialogs. Results come back through a channel and a
//! posted message, after which the folder is reloaded keeping scroll position and selection.

use super::App;
use luna_core::elevate::AdminJob;
use luna_core::ops::{OpKind, OpRequest};
use luna_core::{clipboard, path, CoreError};

/// What to restore after the current folder is listed again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Restore {
    pub offset: f32,
    pub names: Vec<String>,
    pub focus: Option<String>,
    /// Scroll the focused row into view (reloads yes, watcher refreshes no).
    pub reveal: bool,
}

/// A finished background operation: normal tracked work or an undo/redo batch.
pub enum OpResult {
    Normal {
        label: Option<&'static str>,
        result: std::result::Result<luna_core::ops::Tracked, CoreError>,
        stamps: Vec<luna_core::ops::ItemStamp>,
        select: Option<String>,
        start_rename: Option<String>,
    },
    Inverse {
        job: super::undo_ctl::Job,
        label: &'static str,
        outcome: std::result::Result<
            (luna_core::ops::UndoOutcome, Vec<luna_core::ops::ItemStamp>),
            String,
        >,
    },
    Status {
        message: Option<String>,
    },
    AccessDenied {
        job: AdminJob,
        error: String,
    },
}

impl App {
    /// Full paths of the selected entries (falls back to the focused row).
    pub(super) fn selected_paths(&self) -> Vec<String> {
        let mut idx = self.sel.indices();
        if idx.is_empty() {
            idx.extend(self.sel.focus);
        }
        idx.into_iter()
            .filter_map(|i| self.model.entries.get(i))
            .map(|e| path::join(&self.model.path, &e.name))
            .collect()
    }

    pub(super) fn selected_names(&self) -> Vec<String> {
        self.sel
            .indices()
            .into_iter()
            .filter_map(|i| self.model.entries.get(i))
            .map(|e| e.name.clone())
            .collect()
    }

    /// Re-lists the current folder, keeping scroll, selection and focus (by name).
    pub(super) fn reload(&mut self, extra_select: Option<String>) {
        let mut names = self.selected_names();
        let focus = extra_select.clone().or_else(|| {
            self.sel
                .focus
                .and_then(|i| self.model.entries.get(i))
                .map(|e| e.name.clone())
        });
        if let Some(n) = extra_select {
            names = vec![n];
        }
        let restore = Restore {
            offset: self.vp.offset,
            names,
            focus,
            reveal: true,
        };
        let cur = self.model.path.clone();
        self.navigate(cur, false);
        self.restore = Some(restore);
    }

    /// Applies a pending [`Restore`] once the reloaded listing is complete.
    pub(super) fn apply_restore(&mut self) {
        let Some(r) = self.restore.take() else { return };
        let focus = self
            .sel
            .restore_named(&self.model.entries, &r.names, r.focus.as_deref());
        self.vp.row_h = self.row_height();
        self.vp.count = self.virtual_rows();
        self.vp.jump_to(r.offset);
        if let Some(f) = focus.filter(|_| r.reveal) {
            if let Some(row) = self.row_of(f) {
                self.vp.ensure_visible(row);
                self.vp.jump_to(self.vp.target);
            }
        }
    }

    /// Queues a copy-engine operation on a worker thread.
    pub(super) fn run_op(&mut self, req: OpRequest) {
        self.run_op_mode(req, true);
    }

    /// Queues a copy-engine operation with explicit shell interactivity.
    pub(super) fn run_op_mode(&mut self, req: OpRequest, interactive: bool) {
        if !req.sources.is_empty() {
            super::admin_ctl::spawn_tracked_op(
                self.hwnd.0 as usize,
                self.ops_tx.clone(),
                self.view2.conflict_tx.clone(),
                req,
                interactive,
            );
        }
    }

    /// Handles finished operations: shows failures in the status area and reloads.
    pub(super) fn on_ops_done(&mut self) {
        let mut any = false;
        let mut message = None;
        let mut select = None;
        let mut elevate_job = None;
        while let Ok(op) = self.ops_rx.try_recv() {
            any = true;
            match op {
                OpResult::Normal {
                    label,
                    result,
                    stamps,
                    select: s,
                    start_rename,
                } => {
                    message = self.record_normal(result, label, stamps);
                    if s.is_some() {
                        select = s;
                    }
                    if start_rename.is_some() {
                        self.edit.rename_when_listed = start_rename;
                    }
                }
                OpResult::Inverse {
                    job,
                    label,
                    outcome,
                } => {
                    message = match outcome {
                        Ok((out, stamps)) => self
                            .undo_stack
                            .apply_outcome_checked(job, label, out, stamps),
                        Err(name) => Some(crate::i18n::cannot_undo_changed(&name)),
                    };
                }
                OpResult::Status { message: msg } => {
                    message = msg;
                }
                OpResult::AccessDenied { job, error } => {
                    message = Some(error);
                    elevate_job = Some(job);
                }
            }
        }
        if any {
            // Reload clears the status message, so set the result afterwards.
            let pick = select.or_else(|| self.edit.after_rename.take());
            self.reload(pick);
            if self.scene.split {
                // The other pane may be the source or destination: reload it too.
                let _ = self
                    .focus_other()
                    .map(|()| self.reload(None))
                    .and_then(|()| self.focus_other());
            }
            self.flash = message;
            if let Some(job) = elevate_job {
                self.ask_elevate(job);
            }
        }
    }

    pub(super) fn delete_selected(&mut self, permanent: bool) {
        if self.is_recycle() {
            self.delete_recycle_selected();
            return;
        }
        if self.guard_zip_writable() {
            return;
        }
        if self.is_mtp_view() {
            if let Some((dev_id, items)) = self.mtp_selected_segs() {
                let names = self.selected_names();
                self.open_confirm_delete_mtp(dev_id, items, names);
            }
            return;
        }
        let sources = self.selected_paths();
        if sources.is_empty() {
            return;
        }
        match crate::display::delete_confirm_kind(crate::display::opts().confirm_recycle, permanent)
        {
            crate::display::DeleteConfirm::Permanent => self.open_confirm_files(sources, true),
            crate::display::DeleteConfirm::Recycle => self.open_confirm_files(sources, false),
            crate::display::DeleteConfirm::None => self.exec_recycle_files(sources),
        }
    }

    pub(super) fn exec_recycle_files(&mut self, sources: Vec<String>) {
        self.run_op(OpRequest {
            kind: OpKind::Recycle,
            sources,
            dest: None,
        });
    }

    pub(super) fn exec_delete_files(&mut self, sources: Vec<String>) {
        self.run_op_mode(
            OpRequest {
                kind: OpKind::Delete,
                sources,
                dest: None,
            },
            false,
        );
    }

    pub(super) fn copy_selected(&mut self, cut: bool) {
        if self.is_recycle() || (cut && self.guard_zip_writable()) {
            return;
        }
        if self.is_mtp_view() {
            if !cut {
                self.mtp_copy_selected();
            }
            return;
        }
        let paths = self.selected_paths();
        if paths.is_empty() {
            return;
        }
        self.mtp.clipboard = None;
        self.flash = match clipboard::set_files(self.hwnd, &paths, cut) {
            Ok(()) => Some(format!(
                "{} {} item(s)",
                if cut { "Cut" } else { "Copied" },
                paths.len()
            )),
            Err(e) => Some(e.to_string()),
        };
        self.dirty_chrome = true;
    }

    pub(super) fn copy_paths(&mut self) {
        if self.is_recycle() {
            return;
        }
        let text = self.selected_paths().join("\r\n");
        if text.is_empty() {
            return;
        }
        self.flash = Some(match clipboard::set_text(self.hwnd, &text) {
            Ok(()) => "Path copied".to_owned(),
            Err(e) => e.to_string(),
        });
        self.dirty_chrome = true;
    }

    pub(super) fn paste(&mut self) {
        if self.is_home() || self.is_recycle() || self.guard_zip_writable() {
            return;
        }
        if self.mtp_paste() {
            return;
        }
        let Some((sources, cut)) = clipboard::get_files(self.hwnd) else {
            return;
        };
        let kind = if cut { OpKind::Move } else { OpKind::Copy };
        let dest = Some(self.model.path.clone());
        self.run_op(OpRequest {
            kind,
            sources,
            dest,
        });
    }

    pub(super) fn open_selected(&mut self) {
        if self.is_recycle() {
            return;
        }
        let target = self.sel.single().or(self.sel.focus);
        let Some((e, full)) = target.and_then(|i| {
            let e = self.model.entries.get(i)?;
            let full = self.entry_full_path(i)?;
            Some((e, full))
        }) else {
            return;
        };
        let ext = e.ext();
        let is_dir = e.is_dir;
        if self.is_mtp_view() {
            self.mtp_open_selected(full, is_dir);
            return;
        }
        if full.starts_with("::") && !luna_core::wpd_path::is_mtp_path(&full) {
            self.open_default_file(&full);
            return;
        }
        self.open_zip_or_file(is_dir, &ext, full);
    }

    /// Split view: copy (or move) the selection into the other pane's folder.
    pub(super) fn transfer_to_other(&mut self, move_items: bool) {
        if self.is_recycle() {
            return;
        }
        let Some(dest) = self.split_other.as_ref().map(|o| o.path().to_owned()) else {
            return;
        };
        if dest == crate::home::HOME
            || dest == crate::recycle::RECYCLE_BIN
            || dest.eq_ignore_ascii_case(&self.model.path)
        {
            self.flash = Some("Open a different folder in the other pane".to_owned());
            self.dirty_status = true;
            return;
        }
        let kind = if move_items {
            OpKind::Move
        } else {
            OpKind::Copy
        };
        let sources = self.selected_paths();
        if self.is_mtp_view() {
            if let Some((dev_id, items)) = self.mtp_selected_segs() {
                self.mtp_download_to_pc(dev_id, items, dest);
            }
            return;
        }
        if luna_core::wpd_path::is_mtp_path(&dest) {
            self.mtp_upload_from_pc(sources, dest);
            return;
        }
        self.run_op(OpRequest {
            kind,
            sources,
            dest: Some(dest),
        });
    }
}
