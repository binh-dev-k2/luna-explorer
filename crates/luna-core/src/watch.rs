//! Folder change notifications. One small thread per watched folder blocks on a change handle
//! (zero CPU while nothing happens), coalesces bursts, and calls back once things settle.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::path::to_wide_z;
use crate::CoreError;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    FILE_NOTIFY_CHANGE, FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};

/// A burst ends after this much quiet…
const QUIET: Duration = Duration::from_millis(150);
/// …or at the latest after this long, so long copies still refresh about once a second.
const MAX_DELAY: Duration = Duration::from_millis(1000);

const FILTER: FILE_NOTIFY_CHANGE = FILE_NOTIFY_CHANGE(
    FILE_NOTIFY_CHANGE_FILE_NAME.0
        | FILE_NOTIFY_CHANGE_DIR_NAME.0
        | FILE_NOTIFY_CHANGE_ATTRIBUTES.0
        | FILE_NOTIFY_CHANGE_SIZE.0
        | FILE_NOTIFY_CHANGE_LAST_WRITE.0,
);

/// Watches one folder (not its subfolders) until dropped.
pub struct DirWatcher {
    stop: HANDLE,
    thread: Option<JoinHandle<()>>,
}

impl DirWatcher {
    /// Starts watching `path`; `on_change` runs on the watcher thread after each settled burst.
    pub fn start(path: &str, on_change: impl Fn() + Send + 'static) -> Result<Self, CoreError> {
        let err = |e: windows::core::Error| CoreError::Win32 {
            code: e.code().0 as u32,
            path: path.to_owned(),
        };
        let wide = to_wide_z(path);
        // SAFETY: `wide` is NUL-terminated; the handle is closed by the watcher thread.
        let change = unsafe { FindFirstChangeNotificationW(PCWSTR(wide.as_ptr()), false, FILTER) }
            .map_err(err)?;
        // SAFETY: Unnamed manual-reset event owned by this watcher.
        let stop = match unsafe { CreateEventW(None, true, false, None) } {
            Ok(h) => h,
            Err(e) => {
                // SAFETY: Closing the change handle we just opened.
                let _ = unsafe { FindCloseChangeNotification(change) };
                return Err(err(e));
            }
        };
        // Handles are plain kernel handles; pass them as integers to the thread.
        let (c, s) = (change.0 as usize, stop.0 as usize);
        let thread = std::thread::spawn(move || {
            watch_loop(HANDLE(c as *mut _), HANDLE(s as *mut _), &on_change);
        });
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for DirWatcher {
    fn drop(&mut self) {
        // SAFETY: Signals our own event; the thread wakes immediately and exits.
        let _ = unsafe { SetEvent(self.stop) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        // SAFETY: The thread no longer uses the event after joining.
        let _ = unsafe { CloseHandle(self.stop) };
    }
}

enum Woke {
    Stop,
    Change,
    Timeout,
}

fn wait(change: HANDLE, stop: HANDLE, timeout: Duration) -> Woke {
    let ms = u32::try_from(timeout.as_millis()).unwrap_or(INFINITE);
    // SAFETY: Both handles stay open while the loop runs.
    let r = unsafe { WaitForMultipleObjects(&[stop, change], false, ms) };
    if r == WAIT_OBJECT_0 {
        Woke::Stop
    } else if r.0 == WAIT_OBJECT_0.0 + 1 {
        Woke::Change
    } else if r == WAIT_TIMEOUT {
        Woke::Timeout
    } else {
        // WAIT_FAILED (folder or drive gone): stop watching.
        Woke::Stop
    }
}

fn watch_loop(change: HANDLE, stop: HANDLE, on_change: &dyn Fn()) {
    let forever = Duration::from_millis(u64::from(INFINITE));
    'outer: while let Woke::Change = wait(change, stop, forever) {
        let started = Instant::now();
        loop {
            // SAFETY: Re-arms our change handle for the next notification.
            if unsafe { FindNextChangeNotification(change) }.is_err() {
                break 'outer;
            }
            let left = MAX_DELAY.saturating_sub(started.elapsed());
            if left.is_zero() {
                break;
            }
            match wait(change, stop, QUIET.min(left)) {
                Woke::Change => continue,
                Woke::Timeout => break,
                Woke::Stop => break 'outer,
            }
        }
        on_change();
    }
    // SAFETY: Closing the change handle opened in `start`, once.
    let _ = unsafe { FindCloseChangeNotification(change) };
}

#[cfg(test)]
mod tests {
    use super::DirWatcher;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn reports_new_files_once_settled_and_stops_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = channel();
        let w = DirWatcher::start(dir.path().to_str().unwrap(), move || {
            let _ = tx.send(());
        })
        .unwrap();
        for i in 0..5 {
            std::fs::write(dir.path().join(format!("f{i}.txt")), "x").unwrap();
        }
        rx.recv_timeout(Duration::from_secs(5))
            .expect("change reported");
        drop(w);
        // The sender is dropped with the thread, so the channel disconnects.
        while rx.recv_timeout(Duration::from_secs(2)).is_ok() {}
    }

    #[test]
    fn missing_folder_is_an_error() {
        assert!(DirWatcher::start(r"Z:\definitely\not\here", || {}).is_err());
    }
}
