//! Thread-local IFileOperationProgressSink bridge and formatting helpers for tasks.

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

use super::TaskControl;

/// Estimates total `(bytes, items)` for a source path list (depth/count capped for safety).
pub fn estimate_tree(sources: &[String]) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut items = 0usize;
    let mut stack: Vec<std::path::PathBuf> = sources
        .iter()
        .map(Path::new)
        .map(Path::to_path_buf)
        .collect();
    let mut steps = 0usize;
    while let Some(p) = stack.pop() {
        steps += 1;
        if steps > 8000 {
            break;
        }
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.is_dir() {
            items += 1;
            if let Ok(rd) = std::fs::read_dir(&p) {
                for e in rd.flatten() {
                    stack.push(e.path());
                }
            }
        } else {
            items += 1;
            bytes = bytes.saturating_add(meta.len());
        }
    }
    (bytes, items.max(sources.len()))
}

struct SinkHook {
    ctrl: Arc<TaskControl>,
    total_bytes: u64,
    cb: Box<dyn FnMut(u64, u64, usize)>,
}

thread_local! {
    static HOOK: RefCell<Option<SinkHook>> = const { RefCell::new(None) };
}

pub fn has_active_hook() -> bool {
    HOOK.with(|h| h.borrow().is_some())
}

pub fn sink_checkpoint() -> bool {
    let ctrl = HOOK.with(|h| h.borrow().as_ref().map(|x| Arc::clone(&x.ctrl)));
    ctrl.is_none_or(|c| c.checkpoint())
}

pub fn sink_notify(sofar: u32, total: u32, items_done: usize) {
    HOOK.with(|h| {
        if let Some(hook) = h.borrow_mut().as_mut() {
            let done_b = if total > 0 && hook.total_bytes > 0 {
                (hook.total_bytes as u128 * u128::from(sofar) / u128::from(total)) as u64
            } else {
                0
            };
            (hook.cb)(done_b, hook.total_bytes, items_done);
        }
    });
}

pub fn with_task_progress<R>(
    ctrl: Arc<TaskControl>,
    total_bytes: u64,
    cb: impl FnMut(u64, u64, usize) + 'static,
    f: impl FnOnce() -> R,
) -> R {
    HOOK.with(|h| {
        *h.borrow_mut() = Some(SinkHook {
            ctrl,
            total_bytes,
            cb: Box::new(cb),
        });
    });
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            HOOK.with(|h| *h.borrow_mut() = None);
        }
    }
    let _reset = Reset;
    f()
}

pub fn format_speed(bps: u64) -> String {
    if bps == 0 {
        return "0 KB/s".to_owned();
    }
    if bps >= 1024 * 1024 {
        format!("{:.1} MB/s", bps as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB/s", (bps / 1024).max(1))
    }
}

pub fn format_elapsed(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else {
        format!("{:.1}s", ms as f64 / 1000.0)
    }
}
