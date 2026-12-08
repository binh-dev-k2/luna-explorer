//! Startup target recovery, debounced background session saves, and multi-window arbitration.

use std::ffi::c_void;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};

use super::*;
use crate::layout::View;
use luna_core::session::{
    clamp_rect, default_path, is_virtual, monitor_work_areas, read_window_rect, resolve_startup,
    SessionState, StartupAction, TabRecord,
};

#[path = "session_guard.rs"]
mod guard;
use guard::{PrimarySessionGuard, SessionWriter};

const PRIMARY_MUTEX: &str = r"Local\LunaSessionPrimaryMutex";
const SESSION_SAVE_DEBOUNCE_MS: u32 = 1000;
/// Must differ from every other `SetTimer` id on the main window (nav hold uses 0x4C53).
pub(super) const SESSION_SAVE_TIMER: usize = 0x4C54;
const SESSION_FLUSH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1);
pub(super) const WM_SESSION_PRUNE: u32 = WM_APP + 23;

fn view_to_str(v: View) -> &'static str {
    match v {
        View::Details => "details",
        View::Grid => "grid",
        View::Columns => "columns",
    }
}

fn str_to_view(s: &str) -> View {
    match s {
        "grid" => View::Grid,
        "columns" => View::Columns,
        _ => View::Details,
    }
}

pub(super) struct SessionSync {
    guard: std::cell::RefCell<PrimarySessionGuard>,
    writer: std::cell::OnceCell<Option<SessionWriter>>,
    prune_tx: Sender<(u8, Vec<String>)>,
    prune_rx: Receiver<(u8, Vec<String>)>,
}

impl SessionSync {
    pub fn new() -> Self {
        let (prune_tx, prune_rx) = channel();
        Self {
            guard: std::cell::RefCell::new(PrimarySessionGuard::acquire(PRIMARY_MUTEX)),
            writer: std::cell::OnceCell::new(),
            prune_tx,
            prune_rx,
        }
    }

    /// `true` when this window owns `session.dat`; a secondary window takes over once the
    /// primary has closed, so the last open window's tabs are what gets restored.
    pub fn is_primary(&self) -> bool {
        self.guard.borrow_mut().try_promote(PRIMARY_MUTEX)
    }

    fn writer(&self) -> Option<&SessionWriter> {
        self.writer
            .get_or_init(|| default_path().and_then(SessionWriter::spawn))
            .as_ref()
    }
}

pub(super) type Placement = (i32, i32, i32, i32, bool);

pub(super) fn load_session_and_placement(
    at: Option<(i32, i32)>,
    scale: f32,
) -> (SessionState, Option<Placement>) {
    let session = default_path()
        .as_deref()
        .map(SessionState::load)
        .unwrap_or_default();
    let initial_rect = if at.is_some() {
        None
    } else {
        session.window.map(|rect| {
            let monitors = monitor_work_areas();
            let min_w = (640.0 * scale) as i32;
            let min_h = (420.0 * scale) as i32;
            let c = clamp_rect(rect, &monitors, min_w, min_h);
            (c.x, c.y, c.w, c.h, c.maximized)
        })
    };
    (session, initial_rect)
}

impl App {
    pub(super) fn apply_startup(&mut self, launch: &LaunchArgs, session: &SessionState) {
        let mode = crate::display::opts().startup_mode as u8;
        // Never call synchronous Path::exists on UI startup; check off-thread below.
        let action = resolve_startup(launch.cli_explicit, &launch.start, mode, session, |_| true);
        let mut check_paths: Vec<String> = Vec::new();
        match action {
            StartupAction::Cli(target) => {
                self.navigate(target, false);
                if let Some(name) = launch.select.clone() {
                    self.restore = Some(Restore {
                        offset: 0.0,
                        names: vec![name.clone()],
                        focus: Some(name),
                        reveal: true,
                    });
                    self.activate_window();
                }
            }
            StartupAction::Folder(target) => {
                if !is_virtual(&target) {
                    check_paths.push(target.clone());
                }
                self.navigate(target, false);
            }
            StartupAction::Home => {
                self.navigate(HOME.to_owned(), false);
            }
            StartupAction::MissingLastFolder => {
                self.navigate(HOME.to_owned(), false);
                self.flash = Some("Previous folder is unavailable; opened Home".to_owned());
            }
            StartupAction::Tabs { tabs, active, .. } => {
                let mut parked = Vec::with_capacity(tabs.len());
                let mut active_rec: Option<(String, View, f32, Vec<String>)> = None;
                for (i, rec) in tabs.into_iter().enumerate() {
                    if !is_virtual(&rec.path) {
                        check_paths.push(rec.path.clone());
                    }
                    let view = str_to_view(&rec.view);
                    if i == active {
                        parked.push(None);
                        active_rec = Some((rec.path, view, rec.scroll, rec.columns));
                    } else {
                        parked.push(Some(tabs::TabState::lazy(
                            rec.path,
                            view,
                            rec.scroll,
                            rec.columns,
                        )));
                    }
                }
                if !parked.is_empty() {
                    self.tabs = parked;
                    self.active_tab = active.min(self.tabs.len() - 1);
                }
                if let Some((path, view, scroll, cols)) = active_rec {
                    self.view = view;
                    self.navigate(path, false);
                    if scroll > 0.0 {
                        self.restore = Some(Restore {
                            offset: scroll,
                            names: Vec::new(),
                            focus: None,
                            reveal: false,
                        });
                    }
                    if !cols.is_empty() {
                        self.restore_miller_columns(&cols);
                    }
                } else {
                    self.navigate(HOME.to_owned(), false);
                }
            }
        }
        if !check_paths.is_empty() {
            let tx = self.session_sync.prune_tx.clone();
            let hwnd = self.hwnd.0 as usize;
            std::thread::spawn(move || {
                let missing: Vec<String> = check_paths
                    .into_iter()
                    .filter(|p| !Path::new(p).exists())
                    .collect();
                if missing.is_empty() {
                    return;
                }
                let _ = tx.send((mode, missing));
                // SAFETY: Notifies main window of unavailable restored paths; ignored if closed.
                let _ = unsafe {
                    PostMessageW(
                        Some(HWND(hwnd as *mut c_void)),
                        WM_SESSION_PRUNE,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            });
        }
    }

    /// Removes restored session tabs/folders verified missing off-thread.
    pub(super) fn on_session_prune(&mut self) -> Result<()> {
        let mut latest = None;
        while let Ok(item) = self.session_sync.prune_rx.try_recv() {
            latest = Some(item);
        }
        let Some((mode, missing)) = latest else {
            return Ok(());
        };
        if mode == 1 {
            if !self.is_home()
                && missing
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&self.model.path))
            {
                self.navigate(HOME.to_owned(), false);
                self.flash =
                    Some(crate::i18n::ts("Previous folder is unavailable; opened Home").to_owned());
                self.dirty_status = true;
                self.dirty_chrome = true;
            }
            return self.request_frame_ok();
        }
        if mode != 2 {
            return Ok(());
        }
        let is_missing = |p: &str| missing.iter().any(|m| m.eq_ignore_ascii_case(p));
        let mut skipped = 0usize;
        let active_was_missing = !self.tabs.is_empty()
            && !self.history.can_back()
            && !self.history.can_forward()
            && is_missing(&self.model.path);
        let mut new_tabs = Vec::with_capacity(self.tabs.len());
        let mut new_active = 0usize;
        for (i, slot) in std::mem::take(&mut self.tabs).into_iter().enumerate() {
            if i == self.active_tab {
                if active_was_missing {
                    skipped += 1;
                } else {
                    new_active = new_tabs.len();
                    new_tabs.push(None);
                }
            } else if let Some(st) = slot {
                if st.is_lazy() && is_missing(st.path()) {
                    skipped += 1;
                } else {
                    new_tabs.push(Some(st));
                }
            }
        }
        if new_tabs.is_empty() {
            self.tabs = vec![None];
            self.active_tab = 0;
            self.navigate(HOME.to_owned(), false);
            self.flash =
                Some(crate::i18n::ts("Previous folder is unavailable; opened Home").to_owned());
        } else {
            self.tabs = new_tabs;
            self.active_tab = new_active.min(self.tabs.len() - 1);
            if active_was_missing {
                if let Some(st) = self.tabs[self.active_tab].take() {
                    self.activate(st)?;
                }
            }
            if skipped > 0 {
                self.flash = Some(format!(
                    "Skipped {skipped} unavailable folder(s) from previous session"
                ));
            }
        }
        self.dirty_tabs = true;
        self.dirty_status = true;
        self.dirty_chrome = true;
        self.save_session();
        self.request_frame_ok()
    }

    fn snapshot_session(&self) -> SessionState {
        let mut tabs = Vec::with_capacity(self.tabs.len());
        for (i, slot) in self.tabs.iter().enumerate() {
            if i == self.active_tab {
                let columns = if self.is_columns_view() {
                    self.view2.miller.column_paths()
                } else {
                    Vec::new()
                };
                tabs.push(TabRecord {
                    path: self.model.path.clone(),
                    view: view_to_str(self.view).to_owned(),
                    scroll: self.vp.offset,
                    columns,
                });
            } else if let Some(st) = slot {
                let (v, off, cols) = st.view_scroll_cols();
                tabs.push(TabRecord {
                    path: st.path().to_owned(),
                    view: view_to_str(v).to_owned(),
                    scroll: off,
                    columns: cols.to_vec(),
                });
            }
        }
        SessionState {
            version: 1,
            window: read_window_rect(self.hwnd),
            last_folder: (!self.model.path.is_empty()).then(|| self.model.path.clone()),
            active_tab: self.active_tab,
            tabs,
        }
    }

    /// Schedules a debounced (~1s) background session write if this is the primary window.
    pub(super) fn save_session(&self) {
        if !self.first_frame_done || !self.session_sync.is_primary() {
            return;
        }
        // SAFETY: One-shot debounce timer on our own main window.
        let _ = unsafe {
            SetTimer(
                Some(self.hwnd),
                SESSION_SAVE_TIMER,
                SESSION_SAVE_DEBOUNCE_MS,
                None,
            )
        };
    }

    /// Runs on `SESSION_SAVE_TIMER`: hands a snapshot to the session writer thread.
    pub(super) fn on_session_save_timer(&self) {
        // SAFETY: Cancels our debounce timer cleanly.
        let _ = unsafe { KillTimer(Some(self.hwnd), SESSION_SAVE_TIMER) };
        if !self.first_frame_done || !self.session_sync.is_primary() {
            return;
        }
        if let Some(w) = self.session_sync.writer() {
            w.save(self.snapshot_session());
        }
    }

    /// On `WM_CLOSE`: queues the final snapshot and waits (bounded) until it is written.
    pub(super) fn flush_session_sync(&self) {
        // SAFETY: Cancels any pending debounced write on close.
        let _ = unsafe { KillTimer(Some(self.hwnd), SESSION_SAVE_TIMER) };
        if !self.first_frame_done || !self.session_sync.is_primary() {
            return;
        }
        if let Some(w) = self.session_sync.writer() {
            w.flush(self.snapshot_session(), SESSION_FLUSH_TIMEOUT);
        }
    }
}
