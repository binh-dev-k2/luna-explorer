//! Background Tasks Queue controller, throttled progress reporter, and floating popover routing.

use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::tasks_view::{self, TaskHit};
use luna_core::task_ops::{TaskControl, TaskKind, TaskRecord, TaskState, TaskStore, TaskUpdate};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_TASK_UPDATE: u32 = WM_APP + 33;

pub(super) struct TasksState {
    pub store: TaskStore,
    pub open: bool,
    pub hover: Option<TaskHit>,
    pub scroll: f32,
    pub tx: Sender<TaskUpdate>,
    pub rx: Receiver<TaskUpdate>,
}

impl Default for TasksState {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            store: TaskStore::default(),
            open: false,
            hover: None,
            scroll: 0.0,
            tx,
            rx,
        }
    }
}

/// Throttled worker-side progress reporter (`<= ~12 Hz` UI wakes).
#[derive(Clone)]
pub(super) struct TaskReporter {
    pub id: u64,
    hwnd: usize,
    tx: Sender<TaskUpdate>,
    last_emit: std::sync::Arc<std::sync::Mutex<Instant>>,
}

impl TaskReporter {
    pub fn progress(
        &self,
        bytes_done: u64,
        bytes_total: u64,
        items_done: usize,
        items_total: usize,
    ) {
        let emit_now = self
            .last_emit
            .lock()
            .map(|mut t| {
                if t.elapsed() >= Duration::from_millis(80) {
                    *t = Instant::now();
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
        if !emit_now {
            return;
        }
        let _ = self.tx.send(TaskUpdate::Progress {
            id: self.id,
            bytes_done,
            bytes_total,
            items_done,
            items_total,
        });
        wake_tasks(self.hwnd);
    }

    pub fn finish(&self, state: TaskState, bytes_done: Option<u64>, items_done: Option<usize>) {
        let _ = self.tx.send(TaskUpdate::Finished {
            id: self.id,
            state,
            bytes_done,
            items_done,
        });
        wake_tasks(self.hwnd);
    }
}

fn wake_tasks(hwnd: usize) {
    // SAFETY: Posting custom notification to main window from background worker.
    let _ = unsafe {
        PostMessageW(
            Some(HWND(hwnd as *mut c_void)),
            WM_TASK_UPDATE,
            WPARAM(0),
            LPARAM(0),
        )
    };
}

impl App {
    pub(super) fn start_managed_task(
        &mut self,
        kind: TaskKind,
        title: String,
        from_path: String,
        to_path: String,
        bytes_total: u64,
        items_total: usize,
    ) -> (Arc<TaskControl>, TaskReporter) {
        let id = self.view2.tasks.store.alloc_id();
        let ctrl = TaskControl::new();
        let rec = TaskRecord {
            id,
            kind,
            title,
            from_path,
            to_path,
            bytes_done: 0,
            bytes_total,
            items_done: 0,
            items_total,
            state: TaskState::Running,
            expanded: false,
            started_at: Instant::now(),
            elapsed_ms: 0,
            avg_speed_bps: 0,
        };
        self.view2.tasks.store.register(rec, Arc::clone(&ctrl));
        self.view2.tasks.open = true;
        self.dirty_status = true;
        let _ = self.paint_tasks_panel();
        self.request_frame();
        let reporter = TaskReporter {
            id,
            hwnd: self.hwnd.0 as usize,
            tx: self.view2.tasks.tx.clone(),
            last_emit: Arc::new(std::sync::Mutex::new(
                Instant::now() - Duration::from_secs(1),
            )),
        };
        (ctrl, reporter)
    }

    pub(super) fn on_task_update(&mut self) -> Result<()> {
        let mut any = false;
        while let Ok(upd) = self.view2.tasks.rx.try_recv() {
            any = true;
            self.view2.tasks.store.apply(upd);
        }
        if any {
            self.dirty_status = true;
            if self.view2.tasks.open {
                self.paint_tasks_panel()?;
            }
            self.request_frame();
        }
        Ok(())
    }

    pub(super) fn toggle_tasks_panel(&mut self) -> Result<()> {
        self.view2.tasks.open = !self.view2.tasks.open;
        self.dirty_status = true;
        self.paint_tasks_panel()?;
        self.request_frame_ok()
    }

    pub(super) fn paint_tasks_panel(&mut self) -> Result<()> {
        if !self.view2.tasks.open {
            return self
                .scene
                .paint_tasks(&self.gpu, &self.fonts, None, &|_, _, _| {});
        }
        let s = self.scene.scale;
        let tasks = self.view2.tasks.store.tasks.clone();
        let max_sc = tasks_view::max_scroll(&tasks, s);
        self.view2.tasks.scroll = self.view2.tasks.scroll.clamp(0.0, max_sc);
        let scroll = self.view2.tasks.scroll;
        let hover = self.view2.tasks.hover;
        let (pw, ph) = tasks_view::popup_size(&tasks, s);
        let (px, py) = tasks_view::popup_origin(
            self.scene.width as f32,
            self.scene.status_y() as f32,
            pw,
            ph,
            s,
        );
        let at = Some((px, py, pw.ceil() as u32, ph.ceil() as u32));
        let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
            tasks_view::paint(p, w, h, &tasks, scroll, hover);
        };
        self.scene.paint_tasks(&self.gpu, &self.fonts, at, &paint)
    }

    pub(super) fn tasks_hover(&mut self, x: f32, y: f32) -> Result<bool> {
        if !self.view2.tasks.open {
            return Ok(false);
        }
        let s = self.scene.scale;
        let tasks = &self.view2.tasks.store.tasks;
        let (pw, ph) = tasks_view::popup_size(tasks, s);
        let (px, py) = tasks_view::popup_origin(
            self.scene.width as f32,
            self.scene.status_y() as f32,
            pw,
            ph,
            s,
        );
        if x < px || x >= px + pw || y < py || y >= py + ph {
            if self.view2.tasks.hover.take().is_some() {
                self.paint_tasks_panel()?;
                self.request_frame();
            }
            return Ok(false);
        }
        let next = tasks_view::hit_test(tasks, px, py, self.view2.tasks.scroll, x, y, s);
        if next != self.view2.tasks.hover {
            self.view2.tasks.hover = next;
            self.paint_tasks_panel()?;
            self.request_frame();
        }
        Ok(true)
    }

    pub(super) fn tasks_wheel(&mut self, x: f32, y: f32, delta: i16) -> Result<bool> {
        if !self.view2.tasks.open {
            return Ok(false);
        }
        let s = self.scene.scale;
        let tasks = &self.view2.tasks.store.tasks;
        let (pw, ph) = tasks_view::popup_size(tasks, s);
        let (px, py) = tasks_view::popup_origin(
            self.scene.width as f32,
            self.scene.status_y() as f32,
            pw,
            ph,
            s,
        );
        if x < px || x >= px + pw || y < py || y >= py + ph {
            return Ok(false);
        }
        let max_sc = tasks_view::max_scroll(tasks, s);
        let step = -f32::from(delta) / 120.0 * 32.0 * s;
        self.view2.tasks.scroll = (self.view2.tasks.scroll + step).clamp(0.0, max_sc);
        self.paint_tasks_panel()?;
        self.request_frame();
        Ok(true)
    }

    pub(super) fn tasks_click(&mut self, x: f32, y: f32) -> Result<bool> {
        if !self.view2.tasks.open {
            return Ok(false);
        }
        let s = self.scene.scale;
        let tasks = &self.view2.tasks.store.tasks;
        let (pw, ph) = tasks_view::popup_size(tasks, s);
        let (px, py) = tasks_view::popup_origin(
            self.scene.width as f32,
            self.scene.status_y() as f32,
            pw,
            ph,
            s,
        );
        if x < px || x >= px + pw || y < py || y >= py + ph {
            return Ok(false);
        }
        if let Some(hit) = tasks_view::hit_test(tasks, px, py, self.view2.tasks.scroll, x, y, s) {
            match hit {
                TaskHit::Collapse => self.view2.tasks.open = false,
                TaskHit::ClearAll => self.view2.tasks.store.clear_finished(),
                TaskHit::ToggleExpand(id) => self.view2.tasks.store.toggle_expand(id),
                TaskHit::PauseResume(id) => self.view2.tasks.store.toggle_pause(id),
                TaskHit::Cancel(id) => self.view2.tasks.store.cancel(id),
                TaskHit::Dismiss(id) => self.view2.tasks.store.dismiss(id),
            }
            self.dirty_status = true;
            self.paint_tasks_panel()?;
            self.request_frame();
        }
        Ok(true)
    }
}
