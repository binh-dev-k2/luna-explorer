//! Shared background Tasks Queue model, lock-free Pause/Cancel control, and copy-sink bridge.

#[path = "task_sink.rs"]
mod sink;
pub use sink::{
    estimate_tree, format_elapsed, format_speed, has_active_hook, sink_checkpoint, sink_notify,
    with_task_progress,
};

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
    Copy,
    Move,
    Delete,
    Compress,
    Extract,
    Rename,
    Convert,
    DuplicateScan,
}

impl TaskKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Copy => "Copy",
            Self::Move => "Move",
            Self::Delete => "Delete",
            Self::Compress => "Compress",
            Self::Extract => "Extract",
            Self::Rename => "Batch Rename",
            Self::Convert => "Image Convert",
            Self::DuplicateScan => "Duplicate Scan",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskState {
    Running,
    Paused,
    Completed,
    Failed(String),
    Cancelled,
}

impl TaskState {
    pub const fn is_active(&self) -> bool {
        matches!(self, Self::Running | Self::Paused)
    }

    pub const fn status_key(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed(_) => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Lock-free + Condvar control shared between UI and any worker task.
#[derive(Default)]
pub struct TaskControl {
    paused: AtomicBool,
    cancelled: AtomicBool,
    gate: (Mutex<bool>, Condvar),
    pid: Mutex<Option<u32>>,
}

impl TaskControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn set_paused(&self, pause: bool) {
        self.paused.store(pause, Ordering::Release);
        let (lock, cv) = &self.gate;
        if let Ok(mut guard) = lock.lock() {
            *guard = pause;
            if !pause {
                cv.notify_all();
            }
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.set_paused(false);
        if let Ok(guard) = self.pid.lock() {
            if let Some(pid) = *guard {
                terminate_pid(pid);
            }
        }
    }

    pub fn set_child_pid(&self, pid: Option<u32>) {
        if let Ok(mut guard) = self.pid.lock() {
            *guard = pid;
        }
        if pid.is_some() && self.is_cancelled() {
            if let Some(p) = pid {
                terminate_pid(p);
            }
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// Blocks cleanly while paused without CPU spin; returns `false` when cancelled.
    pub fn checkpoint(&self) -> bool {
        if self.is_cancelled() {
            return false;
        }
        if self.is_paused() {
            let (lock, cv) = &self.gate;
            if let Ok(mut guard) = lock.lock() {
                while *guard && !self.is_cancelled() {
                    if let Ok((next, _)) = cv.wait_timeout(guard, Duration::from_millis(120)) {
                        guard = next;
                    } else {
                        break;
                    }
                }
            }
        }
        !self.is_cancelled()
    }
}

fn terminate_pid(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    // SAFETY: Best-effort cancellation of a child archiver process spawned by Luna.
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
        }
    }
}

#[derive(Clone, Debug)]
pub struct TaskRecord {
    pub id: u64,
    pub kind: TaskKind,
    pub title: String,
    pub from_path: String,
    pub to_path: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub items_done: usize,
    pub items_total: usize,
    pub state: TaskState,
    pub expanded: bool,
    pub started_at: Instant,
    pub elapsed_ms: u64,
    pub avg_speed_bps: u64,
}

impl TaskRecord {
    pub fn fraction(&self) -> f32 {
        if self.bytes_total > 0 {
            (self.bytes_done as f64 / self.bytes_total as f64).clamp(0.0, 1.0) as f32
        } else if self.items_total > 0 {
            (self.items_done as f64 / self.items_total as f64).clamp(0.0, 1.0) as f32
        } else if matches!(self.state, TaskState::Completed) {
            1.0
        } else {
            0.0
        }
    }
}

#[derive(Clone, Debug)]
pub enum TaskUpdate {
    Started(TaskRecord),
    Progress {
        id: u64,
        bytes_done: u64,
        bytes_total: u64,
        items_done: usize,
        items_total: usize,
    },
    Finished {
        id: u64,
        state: TaskState,
        bytes_done: Option<u64>,
        items_done: Option<usize>,
    },
}

#[derive(Default)]
pub struct TaskStore {
    pub tasks: Vec<TaskRecord>,
    controls: HashMap<u64, Arc<TaskControl>>,
    next_id: u64,
}

impl TaskStore {
    pub fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn register(&mut self, record: TaskRecord, ctrl: Arc<TaskControl>) {
        self.controls.insert(record.id, ctrl);
        self.tasks.insert(0, record);
    }

    pub fn apply(&mut self, upd: TaskUpdate) {
        match upd {
            TaskUpdate::Started(rec) => {
                if !self.tasks.iter().any(|t| t.id == rec.id) {
                    self.tasks.insert(0, rec);
                }
            }
            TaskUpdate::Progress {
                id,
                bytes_done,
                bytes_total,
                items_done,
                items_total,
            } => {
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.bytes_done = bytes_done;
                    if bytes_total > 0 {
                        t.bytes_total = bytes_total;
                    }
                    t.items_done = items_done;
                    if items_total > 0 {
                        t.items_total = items_total;
                    }
                    let ms = t.started_at.elapsed().as_millis().max(1) as u64;
                    t.elapsed_ms = ms;
                    if bytes_done > 0 {
                        t.avg_speed_bps = bytes_done.saturating_mul(1000) / ms;
                    }
                }
            }
            TaskUpdate::Finished {
                id,
                state,
                bytes_done,
                items_done,
            } => {
                self.controls.remove(&id);
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.state = state;
                    t.elapsed_ms = t.started_at.elapsed().as_millis() as u64;
                    if let Some(b) = bytes_done {
                        t.bytes_done = b;
                    } else if matches!(t.state, TaskState::Completed) && t.bytes_total > 0 {
                        t.bytes_done = t.bytes_total;
                    }
                    if let Some(i) = items_done {
                        t.items_done = i;
                    } else if matches!(t.state, TaskState::Completed) && t.items_total > 0 {
                        t.items_done = t.items_total;
                    }
                    if t.bytes_done > 0 && t.elapsed_ms > 0 {
                        t.avg_speed_bps = t.bytes_done.saturating_mul(1000) / t.elapsed_ms;
                    }
                }
            }
        }
    }

    pub fn toggle_pause(&mut self, id: u64) {
        let Some(ctrl) = self.controls.get(&id).cloned() else {
            return;
        };
        let next = !ctrl.is_paused();
        ctrl.set_paused(next);
        if let Some(t) = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id && t.state.is_active())
        {
            t.state = if next {
                TaskState::Paused
            } else {
                TaskState::Running
            };
        }
    }

    pub fn cancel(&mut self, id: u64) {
        if let Some(ctrl) = self.controls.get(&id) {
            ctrl.cancel();
        }
        if let Some(t) = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id && t.state.is_active())
        {
            t.state = TaskState::Cancelled;
        }
    }

    pub fn dismiss(&mut self, id: u64) {
        if let Some(pos) = self
            .tasks
            .iter()
            .position(|t| t.id == id && !t.state.is_active())
        {
            self.tasks.remove(pos);
        }
    }

    pub fn toggle_expand(&mut self, id: u64) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            t.expanded = !t.expanded;
        }
    }

    pub fn clear_finished(&mut self) {
        self.tasks.retain(|t| t.state.is_active());
    }

    pub fn active_count(&self) -> usize {
        self.tasks.iter().filter(|t| t.state.is_active()).count()
    }
}

#[cfg(test)]
#[path = "task_ops_tests.rs"]
mod tests;
