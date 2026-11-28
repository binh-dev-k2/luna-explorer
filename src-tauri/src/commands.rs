use crate::commands_tokens::{
    cancel_token, register_op_reporter, register_paste_progress, register_token, ActiveTokenGuard,
    TokenMap,
};
use crate::error::AppError;
use crate::fs;
use crate::fs::size::SizeEngine;
use crate::fs::watch::DirWatcher;
use crate::model::{
    AppSession, AppSettings, ContextMenuLabels, ContextMenuResult, DirBatch, DirSizeBatch,
    DriveInfo, FileOpKind, PreviewData, QuickAccessItem, SearchResponse, ShellMenuResponse,
};
use crate::search::usn::MftManager;
use crate::settings;
use crate::shell;
use crate::shell::icon::IconCache;
use crate::shell::shell_menu::ShellMenuManager;
use crate::shell::sta::StaRunner;
use crate::shell::thumb::ThumbEngine;
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;
use tauri::{Emitter, Manager, State};

/// Shared application state tracking active requests, COM STA workers, icon cache, size engine, and watcher.
pub struct AppState {
    next_gen: AtomicU64,
    active_lists: TokenMap,
    active_sizes: TokenMap,
    active_searches: TokenMap,
    active_ops: TokenMap,
    sta: StaRunner,
    shell_menu: ShellMenuManager,
    thumbs: ThumbEngine,
    icon_cache: Mutex<IconCache>,
    mft: Arc<MftManager>,
    size_engine: SizeEngine,
    watcher: DirWatcher,
    initial_open_path: Mutex<Option<String>>,
}

impl Default for AppState {
    fn default() -> Self {
        let mft = Arc::new(MftManager::new());
        let initial = shell::launch_args::extract_launch_dir_from_args(std::env::args());
        Self {
            next_gen: AtomicU64::new(0),
            active_lists: Mutex::new(HashMap::new()),
            active_sizes: Mutex::new(HashMap::new()),
            active_searches: Mutex::new(HashMap::new()),
            active_ops: Mutex::new(HashMap::new()),
            sta: StaRunner::spawn(),
            shell_menu: ShellMenuManager::spawn(),
            thumbs: ThumbEngine::default(),
            icon_cache: Mutex::new(IconCache::new(2000)),
            size_engine: SizeEngine::with_mft(Arc::clone(&mft)),
            mft,
            watcher: DirWatcher::default(),
            initial_open_path: Mutex::new(initial),
        }
    }
}

/// Streams directory entries for `path` in batches over `channel`.
#[tauri::command]
pub async fn list_dir(
    path: String,
    request_id: u64,
    channel: Channel<DirBatch>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let (gen, token) = register_token(&state.active_lists, &state.next_gen, request_id);
    let _guard = ActiveTokenGuard {
        map: &state.active_lists,
        gen,
    };
    fs::list::list_dir(path, request_id, channel, token).await
}

/// Cancels an in-flight `list_dir` request by `request_id`.
#[tauri::command]
pub fn cancel_list(request_id: u64, state: State<'_, AppState>) -> Result<(), AppError> {
    cancel_token(&state.active_lists, request_id);
    Ok(())
}

/// Streams TreeSize recursive folder sizes for `path` in batches over `channel`.
#[tauri::command]
pub async fn dir_size(
    path: String,
    request_id: u64,
    channel: Channel<DirSizeBatch>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let (gen, token) = register_token(&state.active_sizes, &state.next_gen, request_id);
    let _guard = ActiveTokenGuard {
        map: &state.active_sizes,
        gen,
    };
    fs::size::dir_size(path, request_id, channel, token, &state.size_engine).await
}

/// Cancels an in-flight `dir_size` request by `request_id`.
#[tauri::command]
pub fn cancel_dir_size(request_id: u64, state: State<'_, AppState>) -> Result<(), AppError> {
    cancel_token(&state.active_sizes, request_id);
    Ok(())
}

/// Searches files and folders via `$MFT` (scoped or across all NTFS volumes) with current-dir fallback.
#[tauri::command]
pub async fn search(
    query: String,
    scope: Option<String>,
    fallback_dir: Option<String>,
    state: State<'_, AppState>,
) -> Result<SearchResponse, AppError> {
    let (gen, token) = register_token(&state.active_searches, &state.next_gen, 0);
    let _guard = ActiveTokenGuard {
        map: &state.active_searches,
        gen,
    };
    crate::search::query::search_entries(query, scope, fallback_dir, Arc::clone(&state.mft), token)
        .await
}

/// Returns all mounted Windows logical drives and their volume details.
#[tauri::command]
pub async fn list_drives() -> Result<Vec<DriveInfo>, AppError> {
    fs::drives::list_drives().await
}

/// Returns standard Windows Known Folders for the Quick Access sidebar.
#[tauri::command]
pub async fn list_quick_access() -> Result<Vec<QuickAccessItem>, AppError> {
    fs::quick_access::list_quick_access().await
}

/// Fetches small Shell icons as PNG data URLs for the requested keys.
#[tauri::command]
pub async fn get_icons(
    keys: Vec<String>,
    state: State<'_, AppState>,
) -> Result<HashMap<String, String>, AppError> {
    shell::icon::get_icons(keys, &state.sta, &state.icon_cache).await
}

/// Opens a file or folder via Windows `ShellExecuteExW`.
#[tauri::command]
pub async fn open_path(path: String, state: State<'_, AppState>) -> Result<(), AppError> {
    shell::open::open_path(path, &state.sta).await
}

/// Runs a filesystem operation (`copy`, `move`, `delete`, `recycle`, `rename`, `mkdir`, `newFile`) via `IFileOperation`.
#[tauri::command]
pub async fn file_op(
    kind: FileOpKind,
    sources: Vec<String>,
    dest: Option<String>,
    op_id: Option<u64>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let inv_sources = sources.clone();
    let inv_dest = dest.clone();
    let total = sources.len();
    let (_guard, reporter) =
        register_op_reporter(&state.active_ops, &state.next_gen, kind, total, op_id, app);
    let res =
        fs::ops::run_file_op_with_progress(kind, sources, dest, &state.sta, reporter.clone()).await;
    if res.is_ok() || matches!(res, Err(AppError::Cancelled)) {
        state
            .size_engine
            .invalidate_paths(&inv_sources, inv_dest.as_deref());
    }
    if let Some(ref rep) = reporter {
        rep.emit_terminal(matches!(res, Err(AppError::Cancelled)));
    }
    res
}

/// Cancels an in-flight `file_op` or `clipboard_paste` operation by `op_id`.
#[tauri::command]
pub fn cancel_file_op(op_id: u64, state: State<'_, AppState>) -> Result<(), AppError> {
    cancel_token(&state.active_ops, op_id);
    Ok(())
}

/// Copies or cuts `paths` onto the native Windows clipboard (`CF_HDROP`).
#[tauri::command]
pub async fn clipboard_copy(paths: Vec<String>, cut: bool) -> Result<(), AppError> {
    shell::clipboard::clipboard_copy(paths, cut).await
}

/// Pastes Windows clipboard files (`CF_HDROP`) into `dest` using `IFileOperation`, returning item count.
#[tauri::command]
pub async fn clipboard_paste(
    dest: String,
    op_id: Option<u64>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, AppError> {
    let (_guard, progress_cfg) =
        register_paste_progress(&state.active_ops, &state.next_gen, op_id, app);
    let pasted =
        shell::clipboard::clipboard_paste_with_progress(dest.clone(), &state.sta, progress_cfg)
            .await
            .inspect_err(|e| {
                if matches!(e, AppError::Cancelled) {
                    state.size_engine.invalidate_paths(&[], Some(&dest));
                }
            })?;
    if !pasted.is_empty() {
        state.size_engine.invalidate_paths(&pasted, Some(&dest));
    }
    Ok(pasted.len())
}

/// Watches `path` for changes and emits debounced `"dir-changed"` diff events.
#[tauri::command]
pub async fn watch_dir(
    path: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    state.watcher.watch_with_callback(path, move |ev| {
        let changed_paths = fs::watch::collect_changed_paths(&ev);
        if let Some(app_state) = app.try_state::<AppState>() {
            app_state.size_engine.invalidate_paths(&changed_paths, None);
        }
        let _ = app.emit("dir-changed", &ev);
    })
}

/// Stops watching `path` (or any active watch when `None`).
#[tauri::command]
pub fn unwatch_dir(path: Option<String>, state: State<'_, AppState>) -> Result<(), AppError> {
    state.watcher.unwatch(path.as_deref());
    Ok(())
}

/// Copies plain UTF-16 text (`CF_UNICODETEXT`) onto the Windows clipboard synchronously.
#[tauri::command]
pub fn copy_text(text: String) -> Result<(), AppError> {
    shell::clipboard::write_clipboard_text_sync(&text)
}

/// Opens Windows Terminal (or PowerShell fallback) in `dir`.
#[tauri::command]
pub fn open_terminal(dir: String) -> Result<(), AppError> {
    shell::open::open_terminal_in_dir(&dir)
}

/// Opens the native Windows Properties dialog for `path`.
#[tauri::command]
pub async fn open_properties(path: String, window: tauri::WebviewWindow) -> Result<(), AppError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let _ = tx.send(shell::open::open_properties_sync(&path));
        })
        .map_err(|e| AppError::Internal(e.to_string()))?;
    rx.await
        .map_err(|_| AppError::Internal("Properties dispatch dropped".into()))?
}

/// Queries Windows Shell context menu extensions asynchronously for our custom context menu.
#[tauri::command]
pub async fn query_shell_menu(
    dir: String,
    names: Vec<String>,
    state: State<'_, AppState>,
) -> Result<ShellMenuResponse, AppError> {
    state.shell_menu.query(dir, names).await
}

/// Invokes a shell extension command returned by `query_shell_menu`.
#[tauri::command]
pub async fn invoke_shell_menu_item(
    session_id: u64,
    cmd_id: u32,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let dir = state.shell_menu.invoke(session_id, cmd_id).await?;
    state.size_engine.invalidate_paths(&[dir], None);
    Ok(())
}

/// Closes an active shell extension query session without invoking any item.
#[tauri::command]
pub fn close_shell_menu(session_id: u64, state: State<'_, AppState>) {
    state.shell_menu.close(session_id);
}

/// Extracts or retrieves a cached PNG thumbnail for `path` using up to 4 STA COM workers.
#[tauri::command]
pub async fn get_thumbnail(
    path: String,
    size: u32,
    modified: i64,
    file_size: u64,
    state: State<'_, AppState>,
) -> Result<Option<String>, AppError> {
    state
        .thumbs
        .get_thumbnail(path, size, modified, file_size)
        .await
}

/// Reads structured file preview metadata or up to 5000 text lines for the preview pane.
#[tauri::command]
pub async fn read_preview(path: String) -> Result<PreviewData, AppError> {
    fs::preview::read_preview(path).await
}

/// Loads persisted user settings from `%APPDATA%\luna\settings.json`.
#[tauri::command]
pub fn get_settings() -> AppSettings {
    settings::load_settings()
}

/// Persists user settings atomically to `%APPDATA%\luna\settings.json`.
#[tauri::command]
pub fn set_settings(settings: AppSettings) -> Result<(), AppError> {
    settings::save_settings(&settings)
}

/// Loads persisted tab session from `%APPDATA%\luna\session.json`.
#[tauri::command]
pub fn get_session() -> AppSession {
    settings::load_session()
}

/// Persists tab session atomically to `%APPDATA%\luna\session.json`.
#[tauri::command]
pub fn set_session(session: AppSession) -> Result<(), AppError> {
    settings::save_session(&session)
}

/// Displays the native Windows Shell context menu anchored at `(x, y)` on a dedicated STA thread.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn show_context_menu(
    dir: String,
    names: Vec<String>,
    x: i32,
    y: i32,
    is_pinned: bool,
    labels: ContextMenuLabels,
    state: State<'_, AppState>,
) -> Result<ContextMenuResult, AppError> {
    let res =
        shell::context_menu::show_context_menu(dir.clone(), names, x, y, is_pinned, labels).await?;
    if res.invoked_native {
        state.size_engine.invalidate_paths(&[dir], None);
    }
    Ok(res)
}

/// Returns HKCU `Directory` & `Drive` default-explorer registration status for this executable.
#[tauri::command]
pub fn get_default_explorer_status() -> shell::default_explorer::DefaultExplorerStatus {
    shell::default_explorer::get_default_explorer_status()
}

/// Registers (release only) or restores previous HKCU `Directory` & `Drive` handlers.
#[tauri::command]
pub fn set_default_explorer(
    enabled: bool,
) -> Result<shell::default_explorer::DefaultExplorerStatus, AppError> {
    shell::default_explorer::set_default_explorer(enabled)
}

/// Returns and clears any initial directory path passed when launching Luna Explorer.
#[tauri::command]
pub fn take_initial_open_path(state: State<'_, AppState>) -> Option<String> {
    state
        .initial_open_path
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take()
}

/// Applies matching window/webview background color and reveals the main window after first UI paint.
#[tauri::command]
pub fn show_main_window(
    window: tauri::WebviewWindow,
    theme: Option<String>,
) -> Result<(), AppError> {
    let bg = if theme.as_deref() == Some("light") {
        tauri::window::Color(255, 255, 255, 255)
    } else {
        tauri::window::Color(10, 10, 10, 255)
    };
    let _ = window.set_background_color(Some(bg));
    let _ = window.show();
    crate::perf_log::log_event("first_frame", "");
    let _ = window.set_focus();
    Ok(())
}
