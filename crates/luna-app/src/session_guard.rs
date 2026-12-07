//! Session persistence plumbing: an OS mutex so only one Luna window (the primary, or the one
//! left after it closes) writes `session.dat`, and a single writer thread so saves never overlap.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use luna_core::path::to_wide_z;
use luna_core::session::SessionState;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

pub(super) struct PrimarySessionGuard {
    handle: Option<HANDLE>,
    primary: bool,
}

impl PrimarySessionGuard {
    pub fn acquire(name: &str) -> Self {
        let wide = to_wide_z(name);
        // SAFETY: Creates or opens a named OS synchronization mutex for window arbitration.
        let Ok(h) = (unsafe { CreateMutexW(None, false, PCWSTR(wide.as_ptr())) }) else {
            return Self {
                handle: None,
                primary: true,
            };
        };
        // SAFETY: `GetLastError` immediately inspects whether `CreateMutexW` opened an existing mutex.
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if existed {
            // SAFETY: Secondary window immediately releases its duplicate handle so only primary holds it.
            let _ = unsafe { CloseHandle(h) };
            Self {
                handle: None,
                primary: false,
            }
        } else {
            Self {
                handle: Some(h),
                primary: true,
            }
        }
    }

    #[cfg(test)]
    pub fn is_primary(&self) -> bool {
        self.primary
    }

    /// Takes over as primary when the previous primary window has closed (its mutex is gone).
    pub fn try_promote(&mut self, name: &str) -> bool {
        if !self.primary {
            *self = Self::acquire(name);
        }
        self.primary
    }
}

enum Job {
    Save(SessionState),
    Flush(SessionState, Sender<()>),
}

/// One background thread that writes `session.dat`; queued saves collapse to the newest state.
pub(super) struct SessionWriter {
    tx: Sender<Job>,
}

impl SessionWriter {
    pub fn spawn(path: PathBuf) -> Option<Self> {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("luna-session".into())
            .spawn(move || run_writer(&rx, &path))
            .ok()?;
        Some(Self { tx })
    }

    pub fn save(&self, state: SessionState) {
        let _ = self.tx.send(Job::Save(state));
    }

    /// Queues `state` behind any pending save and waits (bounded) until it is on disk.
    pub fn flush(&self, state: SessionState, timeout: Duration) -> bool {
        let (ack_tx, ack_rx) = channel();
        if self.tx.send(Job::Flush(state, ack_tx)).is_err() {
            return false;
        }
        ack_rx.recv_timeout(timeout).is_ok()
    }
}

fn run_writer(rx: &Receiver<Job>, path: &std::path::Path) {
    while let Ok(first) = rx.recv() {
        let mut acks = Vec::new();
        let mut latest = take(first, &mut acks);
        while let Ok(next) = rx.try_recv() {
            latest = take(next, &mut acks);
        }
        let _ = latest.save(path);
        for ack in acks {
            let _ = ack.send(());
        }
    }
}

fn take(job: Job, acks: &mut Vec<Sender<()>>) -> SessionState {
    match job {
        Job::Save(state) => state,
        Job::Flush(state, ack) => {
            acks.push(ack);
            state
        }
    }
}

impl Drop for PrimarySessionGuard {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            // SAFETY: Releases the owned primary mutex handle acquired in `acquire`.
            let _ = unsafe { CloseHandle(h) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PrimarySessionGuard, SessionState, SessionWriter};
    use std::time::Duration;

    #[test]
    fn primary_guard_arbitrates_and_releases_cleanly() {
        let name = format!(r"Local\LunaTestPrimaryGuard_{}", std::process::id());
        let first = PrimarySessionGuard::acquire(&name);
        assert!(first.is_primary());
        let second = PrimarySessionGuard::acquire(&name);
        assert!(!second.is_primary());
        drop(second);
        drop(first);
        let third = PrimarySessionGuard::acquire(&name);
        assert!(third.is_primary());
    }

    #[test]
    fn secondary_promotes_after_primary_closes() {
        let name = format!(r"Local\LunaTestPromote_{}", std::process::id());
        let first = PrimarySessionGuard::acquire(&name);
        let mut second = PrimarySessionGuard::acquire(&name);
        assert!(!second.try_promote(&name), "primary still alive");
        drop(first);
        assert!(second.try_promote(&name));
    }

    #[test]
    fn writer_keeps_newest_state_and_flush_waits_for_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.dat");
        let writer = SessionWriter::spawn(path.clone()).unwrap();
        let state = |folder: &str| SessionState {
            version: 1,
            last_folder: Some(folder.to_owned()),
            ..Default::default()
        };
        writer.save(state(r"D:\a"));
        writer.save(state(r"D:\b"));
        assert!(writer.flush(state(r"D:\c"), Duration::from_secs(5)));
        let saved = SessionState::load(&path);
        assert_eq!(saved.last_folder.as_deref(), Some(r"D:\c"));
    }
}
