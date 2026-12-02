//! Short-lived UAC elevation workflow via `luna-admin.exe`.

use std::ffi::c_void;
use std::sync::mpsc::Sender;

use super::actions::OpResult;
use super::{App, WM_OPDONE};
use crate::i18n::ts;
use luna_core::elevate::{is_access_denied, run_elevated, AdminJob};
use luna_core::ops::{self, OpRequest};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Runs a copy-engine operation on a background STA thread, reporting `AccessDenied` separately
/// so the UI can offer UAC elevation.
pub(super) fn spawn_tracked_op(
    hwnd: usize,
    tx: Sender<OpResult>,
    req: OpRequest,
    interactive: bool,
) {
    std::thread::spawn(move || {
        // SAFETY: The copy engine requires an STA; this thread owns its COM lifetime.
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let owner = HWND(hwnd as *mut c_void);
        let msg = match ops::perform_tracked(&req, Some(owner), interactive) {
            Err(ref e) if is_access_denied(e) => OpResult::AccessDenied {
                job: AdminJob::Op {
                    kind: req.kind,
                    dest: req.dest,
                    sources: req.sources,
                },
                error: e.to_string(),
            },
            result => OpResult::Normal {
                label: None,
                result,
                select: None,
            },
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
    /// Shows Luna's themed UAC confirmation prompt before spawning `luna-admin.exe`.
    pub(super) fn ask_elevate(&mut self, job: AdminJob) {
        self.open_confirm_elevate(job);
    }

    /// Runs `luna-admin.exe` elevated on a worker thread and posts completion to `WM_OPDONE`.
    pub(super) fn exec_elevate(&mut self, job: AdminJob) {
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let owner = HWND(hwnd as *mut c_void);
            let msg = match run_elevated(Some(owner), &job) {
                Ok(true) => Some(ts("Elevated operation completed").to_owned()),
                Ok(false) => Some(ts("Elevation cancelled").to_owned()),
                Err(e) => Some(e.to_string()),
            };
            let _ = tx.send(OpResult::Status { message: msg });
            // SAFETY: Posting completion notification from worker thread to main window.
            let _ = unsafe { PostMessageW(Some(owner), WM_OPDONE, WPARAM(0), LPARAM(0)) };
        });
    }
}
