//! Short-lived UAC elevation workflow via `luna-admin.exe`.

use std::ffi::c_void;
use std::sync::mpsc::Sender;

use super::actions::OpResult;
use super::{App, WM_OPDONE};
use crate::i18n::ts;
use luna_core::elevate::{is_access_denied, run_elevated, AdminJob};
use luna_core::ops::{self, OpRequest};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Runs a copy-engine operation on a background STA thread, reporting `AccessDenied` separately
/// so the UI can offer UAC elevation.
pub(super) fn spawn_tracked_op(
    hwnd: usize,
    tx: Sender<OpResult>,
    conflict_tx: Sender<super::conflict_ctl::ConflictRequest>,
    req: OpRequest,
    interactive: bool,
    ctrl: std::sync::Arc<luna_core::task_ops::TaskControl>,
    reporter: super::tasks_ctl::TaskReporter,
) {
    std::thread::spawn(move || {
        // SAFETY: The copy engine requires an STA; this thread owns its COM lifetime.
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let owner = HWND(hwnd as *mut c_void);
        let (est_bytes, est_items) = luna_core::task_ops::estimate_tree(&req.sources);
        reporter.progress(0, est_bytes, 0, est_items);
        let prog_rep = reporter.clone();
        let op_res = luna_core::task_ops::with_task_progress(
            std::sync::Arc::clone(&ctrl),
            est_bytes,
            move |done_b, tot_b, done_i| {
                prog_rep.progress(done_b, tot_b, done_i, est_items);
            },
            || {
                ops::perform_with_conflicts(&req, Some(owner), interactive, |info| {
                    let (rtx, rrx) = std::sync::mpsc::sync_channel(1);
                    if conflict_tx
                        .send(super::conflict_ctl::ConflictRequest {
                            info: info.clone(),
                            reply: rtx,
                        })
                        .is_err()
                    {
                        return (ops::ConflictChoice::Cancel, false);
                    }
                    // SAFETY: Wakes UI thread to render the conflict modal dialog.
                    let _ = unsafe {
                        PostMessageW(
                            Some(owner),
                            super::conflict_ctl::WM_CONFLICT,
                            WPARAM(0),
                            LPARAM(0),
                        )
                    };
                    rrx.recv().unwrap_or((ops::ConflictChoice::Cancel, false))
                })
            },
        );
        match &op_res {
            Ok((ops::OpOutcome::Done, ch)) => {
                reporter.finish(
                    luna_core::task_ops::TaskState::Completed,
                    Some(est_bytes),
                    Some(ch.len().max(est_items)),
                );
            }
            Ok((ops::OpOutcome::Aborted, ch)) => {
                reporter.finish(
                    luna_core::task_ops::TaskState::Cancelled,
                    None,
                    Some(ch.len()),
                );
            }
            Err(e) => {
                reporter.finish(
                    luna_core::task_ops::TaskState::Failed(e.to_string()),
                    None,
                    None,
                );
            }
        }
        let msg = match op_res {
            Err(ref e) if is_access_denied(e) => OpResult::AccessDenied {
                job: AdminJob::Op {
                    kind: req.kind,
                    dest: req.dest,
                    sources: req.sources,
                },
                error: e.to_string(),
            },
            result => {
                let stamps = result
                    .as_ref()
                    .map(|(_, ch)| ops::capture_stamps(ch))
                    .unwrap_or_default();
                OpResult::Normal {
                    label: None,
                    result,
                    stamps,
                    select: None,
                    start_rename: None,
                }
            }
        };
        let _ = tx.send(msg);
        if init.is_ok() {
            // SAFETY: Balances the successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
        // SAFETY: Posting (not sending) to our window from a worker thread.
        let _ = unsafe { PostMessageW(Some(owner), WM_OPDONE, WPARAM(0), LPARAM(0)) };
    });
}

impl App {
    /// Automatically invokes `luna-admin.exe` via Windows UAC when an operation needs elevation.
    pub(super) fn ask_elevate(&mut self, job: AdminJob) {
        self.exec_elevate(job);
    }

    /// Runs `luna-admin.exe` elevated on a worker thread and posts completion to `WM_OPDONE`.
    pub(super) fn exec_elevate(&mut self, job: AdminJob) {
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: `ShellExecuteExW` (`runas`) requires COM STA initialized on this thread.
            let com =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            let owner = HWND(hwnd as *mut c_void);
            let res = run_elevated(Some(owner), &job);
            if let Some(log_path) = luna_core::admin_log::default_log_path() {
                let (op, target) = admin_job_summary(&job);
                let outcome = match &res {
                    Ok(true) => "ok".to_owned(),
                    Ok(false) => "cancelled".to_owned(),
                    Err(e) => format!("error: {e}"),
                };
                luna_core::admin_log::append_entry(&log_path, op, &target, &outcome);
            }
            let msg = match res {
                Ok(true) => Some(ts("Elevated operation completed").to_owned()),
                Ok(false) => Some(ts("Elevation cancelled").to_owned()),
                Err(e) => Some(e.to_string()),
            };
            if com.is_ok() {
                // SAFETY: Balances the `CoInitializeEx` initialized on this worker thread.
                unsafe { CoUninitialize() };
            }
            let _ = tx.send(OpResult::Status { message: msg });
            // SAFETY: Posting completion notification from worker thread to main window.
            let _ = unsafe { PostMessageW(Some(owner), WM_OPDONE, WPARAM(0), LPARAM(0)) };
        });
    }
}

fn admin_job_summary(job: &AdminJob) -> (&'static str, String) {
    match job {
        AdminJob::Index => ("ntfs_index", "System drives".to_owned()),
        AdminJob::Rename { path, new_name } => ("rename", format!("{path} -> {new_name}")),
        AdminJob::Op {
            kind,
            dest,
            sources,
        } => {
            let op = match kind {
                luna_core::ops::OpKind::Copy => "copy",
                luna_core::ops::OpKind::Move => "move",
                luna_core::ops::OpKind::Recycle => "recycle",
                luna_core::ops::OpKind::Delete => "delete",
            };
            let first = sources.first().cloned().unwrap_or_default();
            let target = if let Some(d) = dest {
                format!("{first} ({} item(s)) -> {d}", sources.len())
            } else {
                format!("{first} ({} item(s))", sources.len())
            };
            (op, target)
        }
    }
}
