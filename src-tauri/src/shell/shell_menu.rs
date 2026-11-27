use crate::error::AppError;
use crate::model::{ShellMenuItem, ShellMenuResponse};
use crate::shell::context_menu::invoke_shell_verb;
use crate::shell::context_menu_win::{
    bind_shell_context_menu, create_helper_window, strip_extended_prefix, HelperWindowGuard,
    PopupMenuGuard,
};
use crate::shell::shell_menu_parse::{read_menu_items, SHELL_CMD_FIRST, SHELL_CMD_LAST};
use crate::shell::sta::ComGuard;
use crossbeam_channel::{unbounded, Sender, TryRecvError};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use tokio::sync::oneshot;
use windows::core::Interface;
use windows::Win32::Foundation::{CloseHandle, HANDLE, POINT, WAIT_FAILED};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, INFINITE};
use windows::Win32::UI::Shell::{
    IContextMenu, IContextMenu2, IContextMenu3, CMF_EXPLORE, CMF_NORMAL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetCursorPos, MsgWaitForMultipleObjectsEx, PeekMessageW, TranslateMessage,
    MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
};

struct ActiveShellSession {
    session_id: u64,
    dir: String,
    cm: IContextMenu,
    _cm2: Option<IContextMenu2>,
    _cm3: Option<IContextMenu3>,
    _hmenu: PopupMenuGuard,
    helper: HelperWindowGuard,
}

struct WakeEvent(isize);

impl WakeEvent {
    fn new() -> Self {
        // SAFETY: Creates an unnamed auto-reset Win32 event closed cleanly on Drop.
        let raw = unsafe { CreateEventW(None, false, false, None) }
            .map(|h| h.0 as isize)
            .unwrap_or(0);
        Self(raw)
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.0 as *mut c_void)
    }

    fn signal(&self) {
        if self.0 != 0 {
            // SAFETY: `self.0` is a valid event handle owned by this `WakeEvent`.
            let _ = unsafe { SetEvent(self.handle()) };
        }
    }
}

impl Drop for WakeEvent {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: Matches `CreateEventW` allocation once the last `Arc<WakeEvent>` drops.
            let _ = unsafe { CloseHandle(self.handle()) };
        }
    }
}

enum ShellMenuJob {
    Query {
        session_id: u64,
        dir: String,
        names: Vec<String>,
        reply: oneshot::Sender<Result<ShellMenuResponse, AppError>>,
    },
    Invoke {
        session_id: u64,
        cmd_id: u32,
        reply: oneshot::Sender<Result<String, AppError>>,
    },
    Close {
        session_id: u64,
    },
}

fn pump_thread_messages() {
    let mut msg = MSG::default();
    // SAFETY: Drains all queued Win32/COM/OLE messages on the current STA thread.
    while unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
        // SAFETY: Standard Win32 message dispatch loop on STA worker.
        unsafe {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
}

/// Manages a persistent STA COM thread with an active Win32 message pump for Windows Shell addons.
pub struct ShellMenuManager {
    tx: Option<Sender<ShellMenuJob>>,
    wake: Arc<WakeEvent>,
    next_id: AtomicU64,
}

impl Default for ShellMenuManager {
    fn default() -> Self {
        Self::spawn()
    }
}

impl Drop for ShellMenuManager {
    fn drop(&mut self) {
        drop(self.tx.take());
        self.wake.signal();
    }
}

impl ShellMenuManager {
    /// Spawns a warm persistent STA worker thread for shell extension queries and invocations.
    pub fn spawn() -> Self {
        let (tx, rx) = unbounded::<ShellMenuJob>();
        let wake = Arc::new(WakeEvent::new());
        let wake_worker = Arc::clone(&wake);
        let _ = thread::Builder::new()
            .name("luna-shell-menu".to_owned())
            .spawn(move || {
                let _com = ComGuard::enter();
                let mut active: Option<ActiveShellSession> = None;
                loop {
                    let mut disconnected = false;
                    loop {
                        match rx.try_recv() {
                            Ok(job) => handle_job(job, &mut active),
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => {
                                disconnected = true;
                                break;
                            }
                        }
                    }
                    pump_thread_messages();
                    if disconnected {
                        break;
                    }
                    let handles = [wake_worker.handle()];
                    let wait_handles = (wake_worker.0 != 0).then_some(&handles[..]);
                    // SAFETY: Sleeps at 0% CPU until woken by a job signal or STA COM/Win32 message.
                    let waited = unsafe {
                        MsgWaitForMultipleObjectsEx(
                            wait_handles,
                            INFINITE,
                            QS_ALLINPUT,
                            MWMO_INPUTAVAILABLE,
                        )
                    };
                    if waited == WAIT_FAILED {
                        break;
                    }
                }
            });
        Self {
            tx: Some(tx),
            wake,
            next_id: AtomicU64::new(1),
        }
    }

    fn send_job(&self, job: ShellMenuJob) -> Result<(), AppError> {
        let Some(tx) = &self.tx else {
            return Err(AppError::Internal("Shell menu worker stopped".into()));
        };
        tx.send(job)
            .map_err(|_| AppError::Internal("Shell menu worker stopped".into()))?;
        self.wake.signal();
        Ok(())
    }

    /// Queries Windows Shell extensions asynchronously for `dir` and selected `names`.
    pub async fn query(
        &self,
        dir: String,
        names: Vec<String>,
    ) -> Result<ShellMenuResponse, AppError> {
        let session_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.send_job(ShellMenuJob::Query {
            session_id,
            dir,
            names,
            reply: tx,
        })?;
        match tokio::time::timeout(Duration::from_secs(8), rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(AppError::Internal("Shell menu query dropped".into())),
            Err(_) => {
                self.close(session_id);
                Err(AppError::Timeout("shell_menu".into()))
            }
        }
    }

    /// Invokes a shell extension menu command from an active query session and returns the target dir.
    pub async fn invoke(&self, session_id: u64, cmd_id: u32) -> Result<String, AppError> {
        let (tx, rx) = oneshot::channel();
        self.send_job(ShellMenuJob::Invoke {
            session_id,
            cmd_id,
            reply: tx,
        })?;
        rx.await
            .map_err(|_| AppError::Internal("Shell menu invoke dropped".into()))?
    }

    /// Releases the active COM context menu session if its `session_id` matches.
    pub fn close(&self, session_id: u64) {
        if let Some(tx) = &self.tx {
            if tx.send(ShellMenuJob::Close { session_id }).is_ok() {
                self.wake.signal();
            }
        }
    }
}

fn handle_job(job: ShellMenuJob, active: &mut Option<ActiveShellSession>) {
    match job {
        ShellMenuJob::Query {
            session_id,
            dir,
            names,
            reply,
        } => {
            *active = None;
            let res = query_session(session_id, &dir, &names).map(|(session, items)| {
                *active = Some(session);
                ShellMenuResponse { session_id, items }
            });
            let _ = reply.send(res);
        }
        ShellMenuJob::Invoke {
            session_id,
            cmd_id,
            reply,
        } => {
            let taken = active.take_if(|s| s.session_id == session_id);
            let _ = reply.send(invoke_session(taken, cmd_id));
            pump_thread_messages();
        }
        ShellMenuJob::Close { session_id } => {
            let _ = active.take_if(|s| s.session_id == session_id);
        }
    }
}

fn query_session(
    session_id: u64,
    dir: &str,
    names: &[String],
) -> Result<(ActiveShellSession, Vec<ShellMenuItem>), AppError> {
    let helper = create_helper_window(false)?;
    let clean_dir = strip_extended_prefix(dir);
    let cm = bind_shell_context_menu(&clean_dir, names, helper.hwnd())?;
    let hmenu = PopupMenuGuard::create()?;
    // SAFETY: Populates `hmenu` with shell extension commands owned by the bound `IContextMenu`.
    unsafe {
        cm.QueryContextMenu(
            hmenu.0,
            0,
            SHELL_CMD_FIRST,
            SHELL_CMD_LAST,
            CMF_NORMAL | CMF_EXPLORE,
        )
    }
    .ok()
    .map_err(|e| AppError::Internal(e.to_string()))?;

    let cm2: Option<IContextMenu2> = cm.cast().ok();
    let cm3: Option<IContextMenu3> = cm.cast().ok();
    let items = read_menu_items(hmenu.0, &cm, cm2.as_ref(), cm3.as_ref(), 0);
    let session = ActiveShellSession {
        session_id,
        dir: clean_dir,
        cm,
        _cm2: cm2,
        _cm3: cm3,
        _hmenu: hmenu,
        helper,
    };
    Ok((session, items))
}

fn invoke_session(session: Option<ActiveShellSession>, cmd_id: u32) -> Result<String, AppError> {
    let Some(session) = session else {
        return Err(AppError::NotFound("Phiên menu không còn hiệu lực".into()));
    };
    if cmd_id < SHELL_CMD_FIRST {
        return Err(AppError::InvalidPath("Mã lệnh menu không hợp lệ".into()));
    }
    let mut pt = POINT::default();
    // SAFETY: Captures current screen coordinates for context-sensitive shell commands.
    let _ = unsafe { GetCursorPos(&raw mut pt) };
    invoke_shell_verb(
        &session.cm,
        session.helper.hwnd(),
        (cmd_id - SHELL_CMD_FIRST) as usize,
        &session.dir,
        pt,
    )?;
    pump_thread_messages();
    Ok(session.dir)
}

#[cfg(test)]
mod tests {
    use super::ShellMenuManager;

    #[test]
    fn shell_menu_manager_queries_and_closes_temp_dir() {
        let dir = std::env::temp_dir();
        let manager = ShellMenuManager::spawn();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("tokio runtime");
        let resp = rt
            .block_on(manager.query(dir.to_string_lossy().into_owned(), Vec::new()))
            .expect("shell menu query succeeds");
        assert!(resp.session_id >= 1);
        manager.close(resp.session_id);
    }

    #[test]
    fn shell_menu_manager_rapid_query_close_and_drop() {
        let dir = std::env::temp_dir().to_string_lossy().into_owned();
        let manager = ShellMenuManager::spawn();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("tokio runtime");
        let first = rt
            .block_on(manager.query(dir.clone(), Vec::new()))
            .expect("first query");
        let second = rt
            .block_on(manager.query(dir, Vec::new()))
            .expect("second query");
        assert!(second.session_id > first.session_id);
        manager.close(second.session_id);
        drop(manager);
    }
}
