//! Short-lived elevated worker invoked via UAC when an operation hits Access Denied.
#![windows_subsystem = "windows"]

use std::sync::atomic::AtomicBool;

use luna_core::elevate::{decode_cli_arg, validate_job, AdminJob};
use luna_core::ntfs_index::build_or_update;
use luna_core::ntfs_store::{default_path, SearchIndex};
use luna_core::ops::{perform, rename, OpOutcome, OpRequest};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

fn run() -> Result<(), ()> {
    let job_arg = std::env::args().nth(1).ok_or(())?;
    let job = decode_cli_arg(&job_arg).map_err(|_| ())?;
    validate_job(&job).map_err(|_| ())?;

    // SAFETY: Copy-engine shell operations require an initialized COM STA thread.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let res = match job {
        AdminJob::Op {
            kind,
            dest,
            sources,
        } => perform(
            &OpRequest {
                kind,
                sources,
                dest,
            },
            None,
            false,
        )
        .map(|o| matches!(o, OpOutcome::Done)),
        AdminJob::Rename { path, new_name } => {
            rename(&path, &new_name, None, false).map(|o| matches!(o, OpOutcome::Done))
        }
        AdminJob::Index => {
            let store = default_path();
            let prev = store.as_deref().and_then(SearchIndex::load);
            let report = build_or_update(prev, &AtomicBool::new(false));
            if let Some(p) = store.as_deref() {
                report.index.save(p).map(|()| true)
            } else {
                Ok(true)
            }
        }
    };
    if com.is_ok() {
        // SAFETY: Balances `CoInitializeEx` initialized on this thread above.
        unsafe { CoUninitialize() };
    }
    match res {
        Ok(true) => Ok(()),
        _ => Err(()),
    }
}

fn main() {
    if run().is_err() {
        std::process::exit(1);
    }
}
