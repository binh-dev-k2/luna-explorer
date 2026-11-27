use crate::error::AppError;
use crossbeam_channel::{unbounded, Sender};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use tokio::sync::oneshot;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

type Job = Box<dyn FnOnce() + Send + 'static>;

pub(crate) struct ComGuard {
    initialized: bool,
}

impl ComGuard {
    /// Initializes COM STA on the current thread and uninitializes on drop.
    pub(crate) fn enter() -> Self {
        // SAFETY: Matches `CoUninitialize` in `Drop` when initialization succeeds.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            initialized: hr.is_ok(),
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: Matches a successful `CoInitializeEx` call on this exact thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn spawn_sta_worker() -> Sender<Job> {
    let (tx, rx) = unbounded::<Job>();
    thread::Builder::new()
        .name("luna-shell-sta".to_owned())
        .spawn(move || {
            let _com_guard = ComGuard::enter();
            while let Ok(job) = rx.recv() {
                job();
            }
        })
        .ok();
    tx
}

/// Executes COM/Shell operations on a dedicated Single-Threaded Apartment (STA) thread.
pub struct StaRunner {
    sender: Mutex<Sender<Job>>,
}

impl Default for StaRunner {
    fn default() -> Self {
        Self::spawn()
    }
}

impl StaRunner {
    /// Spawns a new STA worker thread ready to process Shell/COM closures.
    pub fn spawn() -> Self {
        Self {
            sender: Mutex::new(spawn_sta_worker()),
        }
    }

    fn current_sender(&self) -> Sender<Job> {
        self.sender
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn replace_worker(&self) {
        let mut guard = self
            .sender
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = spawn_sta_worker();
    }

    /// Runs `job` on the STA thread, replacing the worker if it times out or dies.
    pub async fn run_with_timeout<T, F>(
        &self,
        label: &'static str,
        timeout: Duration,
        job: F,
    ) -> Result<T, AppError>
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T, AppError> + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        let wrapped: Job = Box::new(move || {
            let _ = tx.send(job());
        });
        if self.current_sender().send(wrapped).is_err() {
            self.replace_worker();
            return Err(AppError::Internal(format!(
                "STA worker không phản hồi ({label})"
            )));
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => {
                self.replace_worker();
                Err(AppError::Internal(format!(
                    "STA worker dừng đột ngột ({label})"
                )))
            }
            Err(_) => {
                self.replace_worker();
                Err(AppError::Timeout(label.to_owned()))
            }
        }
    }
}
