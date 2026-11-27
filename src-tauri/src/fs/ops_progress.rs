use crate::error::AppError;
use crate::model::{CancelToken, FileOpKind, FileOpPhase, FileOpProgressEvent};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{implement, Error as WinError, Ref, HRESULT, PCWSTR};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
    COPYENGINE_E_USER_CANCELLED, SIGDN_NORMALDISPLAY,
};

const EMIT_THROTTLE: Duration = Duration::from_millis(50);

/// Callback type delivering throttled bulk operation progress snapshots.
pub type ProgressEmitFn = Arc<dyn Fn(FileOpProgressEvent) + Send + Sync>;

/// Streams `IFileOperationProgressSink` updates and cooperative cancellation checks.
#[derive(Clone)]
pub struct FileOpProgressReporter {
    op_id: u64,
    kind: FileOpKind,
    total_items: usize,
    cancel: CancelToken,
    emit: ProgressEmitFn,
    processed: Arc<AtomicUsize>,
    last_emit: Arc<Mutex<Instant>>,
}

impl FileOpProgressReporter {
    /// Creates a progress reporter starting at 0 processed items for `total_items`.
    pub fn new(
        op_id: u64,
        kind: FileOpKind,
        total_items: usize,
        cancel: CancelToken,
        emit: ProgressEmitFn,
    ) -> Self {
        let initial_past = Instant::now()
            .checked_sub(EMIT_THROTTLE)
            .unwrap_or_else(Instant::now);
        Self {
            op_id,
            kind,
            total_items,
            cancel,
            emit,
            processed: Arc::new(AtomicUsize::new(0)),
            last_emit: Arc::new(Mutex::new(initial_past)),
        }
    }

    /// Returns `true` when the frontend requested cancellation for this operation.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// Immediately emits an explicit lifecycle phase without throttling.
    pub fn emit_phase(&self, phase: FileOpPhase, percent: u8, current_item: Option<String>) {
        let processed_items = self.processed.load(Ordering::Relaxed);
        if let Ok(mut guard) = self.last_emit.lock() {
            *guard = Instant::now();
        }
        (self.emit)(FileOpProgressEvent {
            op_id: self.op_id,
            kind: self.kind,
            phase,
            processed_items,
            total_items: self.total_items,
            percent: percent.min(100),
            current_item,
        });
    }

    /// Emits terminal `Done` or `Cancelled` progress summary event.
    pub fn emit_terminal(&self, cancelled: bool) {
        if cancelled {
            let pct = compute_percent(self.processed.load(Ordering::Relaxed), self.total_items);
            self.emit_phase(FileOpPhase::Cancelled, pct, None);
        } else {
            self.processed.store(self.total_items, Ordering::Relaxed);
            self.emit_phase(FileOpPhase::Done, 100, None);
        }
    }

    /// Emits progress throttled to at most once every 50 ms, always flushing final item completion.
    pub fn emit_throttled(
        &self,
        phase: FileOpPhase,
        explicit_pct: Option<u8>,
        item: Option<String>,
    ) {
        let processed_items = self.processed.load(Ordering::Relaxed);
        let at_end = self.total_items > 0 && processed_items >= self.total_items;
        let now = Instant::now();
        {
            let mut guard = self.last_emit.lock().unwrap_or_else(|p| p.into_inner());
            if !at_end && now.duration_since(*guard) < EMIT_THROTTLE {
                return;
            }
            *guard = now;
        }
        let percent =
            explicit_pct.unwrap_or_else(|| compute_percent(processed_items, self.total_items));
        (self.emit)(FileOpProgressEvent {
            op_id: self.op_id,
            kind: self.kind,
            phase,
            processed_items,
            total_items: self.total_items,
            percent: percent.min(100),
            current_item: item,
        });
    }

    /// Registers a COM progress sink on `op` and detaches automatically via RAII guard.
    pub fn attach<'a>(&self, op: &'a IFileOperation) -> Result<AdviseGuard<'a>, AppError> {
        let sink: IFileOperationProgressSink = OpsProgressSink {
            reporter: self.clone(),
        }
        .into();
        // SAFETY: `op` is a live `IFileOperation` on this STA thread and `sink` implements `IFileOperationProgressSink`.
        let cookie = unsafe { op.Advise(&sink) }.map_err(|e| AppError::Internal(e.to_string()))?;
        Ok(AdviseGuard { op, cookie })
    }
}

/// RAII guard unregistering `IFileOperationProgressSink` before `IFileOperation` drops.
pub struct AdviseGuard<'a> {
    op: &'a IFileOperation,
    cookie: u32,
}

impl Drop for AdviseGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: `self.op` outlives this guard on the STA thread and `self.cookie` came from `Advise`.
        let _ = unsafe { self.op.Unadvise(self.cookie) };
    }
}

fn compute_percent(processed: usize, total: usize) -> u8 {
    if total == 0 {
        0
    } else {
        ((processed as u64 * 100) / total as u64).min(100) as u8
    }
}

fn shell_item_name(item: &Ref<'_, IShellItem>) -> Option<String> {
    let shell_item = item.as_ref()?;
    // SAFETY: `shell_item` is a valid `IShellItem` passed synchronously by Windows Shell.
    let pwstr = unsafe { shell_item.GetDisplayName(SIGDN_NORMALDISPLAY) }.ok()?;
    if pwstr.is_null() {
        return None;
    }
    // SAFETY: `pwstr` was allocated by `IShellItem::GetDisplayName` as NUL-terminated UTF-16.
    let name = unsafe { pwstr.to_string() }.ok();
    // SAFETY: Releases the COM string buffer allocated by `GetDisplayName`.
    unsafe { CoTaskMemFree(Some(pwstr.0.cast())) };
    name
}

#[implement(IFileOperationProgressSink)]
struct OpsProgressSink {
    reporter: FileOpProgressReporter,
}

impl OpsProgressSink {
    fn check_cancel(&self) -> windows_core::Result<()> {
        if self.reporter.is_cancelled() {
            Err(WinError::from(COPYENGINE_E_USER_CANCELLED))
        } else {
            Ok(())
        }
    }

    fn on_item(&self, item: &Ref<'_, IShellItem>, post: bool) -> windows_core::Result<()> {
        if post {
            self.reporter.processed.fetch_add(1, Ordering::Relaxed);
        } else {
            self.check_cancel()?;
        }
        self.reporter
            .emit_throttled(FileOpPhase::Running, None, shell_item_name(item));
        Ok(())
    }
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for OpsProgressSink_Impl {
    fn StartOperations(&self) -> windows_core::Result<()> {
        self.check_cancel()?;
        self.reporter.emit_phase(FileOpPhase::Running, 0, None);
        Ok(())
    }
    fn FinishOperations(&self, _hr: HRESULT) -> windows_core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(
        &self,
        _f: u32,
        it: Ref<'_, IShellItem>,
        _n: &PCWSTR,
    ) -> windows_core::Result<()> {
        self.on_item(&it, false)
    }
    fn PostRenameItem(
        &self,
        _f: u32,
        _it: Ref<'_, IShellItem>,
        _n: &PCWSTR,
        _hr: HRESULT,
        _c: Ref<'_, IShellItem>,
    ) -> windows_core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _f: u32,
        it: Ref<'_, IShellItem>,
        _d: Ref<'_, IShellItem>,
        _n: &PCWSTR,
    ) -> windows_core::Result<()> {
        self.on_item(&it, false)
    }
    fn PostMoveItem(
        &self,
        _f: u32,
        it: Ref<'_, IShellItem>,
        _d: Ref<'_, IShellItem>,
        _n: &PCWSTR,
        _hr: HRESULT,
        _c: Ref<'_, IShellItem>,
    ) -> windows_core::Result<()> {
        self.on_item(&it, true)
    }
    fn PreCopyItem(
        &self,
        _f: u32,
        it: Ref<'_, IShellItem>,
        _d: Ref<'_, IShellItem>,
        _n: &PCWSTR,
    ) -> windows_core::Result<()> {
        self.on_item(&it, false)
    }
    fn PostCopyItem(
        &self,
        _f: u32,
        it: Ref<'_, IShellItem>,
        _d: Ref<'_, IShellItem>,
        _n: &PCWSTR,
        _hr: HRESULT,
        _c: Ref<'_, IShellItem>,
    ) -> windows_core::Result<()> {
        self.on_item(&it, true)
    }
    fn PreDeleteItem(&self, _f: u32, it: Ref<'_, IShellItem>) -> windows_core::Result<()> {
        self.on_item(&it, false)
    }
    fn PostDeleteItem(
        &self,
        _f: u32,
        it: Ref<'_, IShellItem>,
        _hr: HRESULT,
        _c: Ref<'_, IShellItem>,
    ) -> windows_core::Result<()> {
        self.on_item(&it, true)
    }
    fn PreNewItem(
        &self,
        _f: u32,
        it: Ref<'_, IShellItem>,
        _n: &PCWSTR,
    ) -> windows_core::Result<()> {
        self.on_item(&it, false)
    }
    fn PostNewItem(
        &self,
        _f: u32,
        _d: Ref<'_, IShellItem>,
        _n: &PCWSTR,
        _t: &PCWSTR,
        _a: u32,
        _hr: HRESULT,
        _c: Ref<'_, IShellItem>,
    ) -> windows_core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, iworktotal: u32, iworksofar: u32) -> windows_core::Result<()> {
        self.check_cancel()?;
        let pct = (iworktotal > 0)
            .then(|| ((iworksofar as u64 * 100) / iworktotal as u64).min(100) as u8);
        self.reporter
            .emit_throttled(FileOpPhase::Running, pct, None);
        Ok(())
    }
    fn ResetTimer(&self) -> windows_core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows_core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows_core::Result<()> {
        Ok(())
    }
}
