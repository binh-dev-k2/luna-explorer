use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Metadata for a single filesystem entry matching PLAN.md §3.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub is_dir: bool,
    /// 0 for directories, exact byte size for files.
    pub size: u64,
    /// Last modification timestamp in Unix milliseconds.
    pub modified: i64,
    /// Creation timestamp in Unix milliseconds.
    pub created: i64,
    /// Raw Win32 FILE_ATTRIBUTE_* bitmask.
    pub attrs: u32,
    /// Lowercase file extension without leading dot; empty for directories.
    pub ext: String,
}

/// Streamed directory listing batch sent over Tauri `Channel`.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DirBatch {
    pub request_id: u64,
    pub entries: Vec<FileEntry>,
    pub done: bool,
}

/// Classification of a logical Windows drive.
#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    Cdrom,
    Unknown,
}

/// Information about a logical drive returned by `list_drives`.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DriveInfo {
    pub letter: String,
    pub label: String,
    pub fs_type: String,
    pub total: u64,
    pub free: u64,
    pub kind: DriveKind,
}

/// Lightweight lock-free cancellation token for directory enumeration.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// Creates an active, uncancelled token.
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    /// Signals cancellation to any worker polling this token.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    /// Returns `true` if cancellation was requested.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// Supported filesystem operation kinds across Phase 2 and Phase 3.
#[derive(Debug, Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FileOpKind {
    Copy,
    Move,
    Delete,
    Recycle,
    Rename,
    Mkdir,
    NewFile,
}

/// Lifecycle phase of a background file operation streamed to the UI.
#[derive(Debug, Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FileOpPhase {
    Preparing,
    Running,
    Done,
    Cancelled,
}

/// Real-time progress update emitted while Win32 `IFileOperation` processes bulk items.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileOpProgressEvent {
    pub op_id: u64,
    pub kind: FileOpKind,
    pub phase: FileOpPhase,
    pub processed_items: usize,
    pub total_items: usize,
    pub percent: u8,
    pub current_item: Option<String>,
}

/// TreeSize metrics for a single immediate entry inside a scanned directory.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DirSizeItem {
    pub name: String,
    pub size: u64,
    pub allocated: u64,
    pub files: u64,
    pub folders: u64,
    pub scanning: bool,
}

/// Engine source that produced a TreeSize batch.
#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SizeSource {
    Mft,
    Cache,
    Scan,
}

/// Streamed TreeSize progress and totals batch sent over Tauri `Channel`.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DirSizeBatch {
    pub request_id: u64,
    pub items: Vec<DirSizeItem>,
    pub total_size: u64,
    pub total_allocated: u64,
    pub total_files: u64,
    pub total_folders: u64,
    pub done: bool,
    pub source: SizeSource,
}

/// System Known Folder item shown in the Quick Access navigation sidebar.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuickAccessItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: String,
}

/// Debounced incremental filesystem diff emitted by the directory watcher.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DirChangeEvent {
    pub path: String,
    pub added: Vec<FileEntry>,
    pub removed: Vec<String>,
    pub modified: Vec<FileEntry>,
}

/// Localized labels for Luna Explorer's top section in the native context menu.
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ContextMenuLabels {
    pub copy_path: String,
    pub open_terminal: String,
    pub pin_folder: String,
    pub unpin_folder: String,
    pub new_folder: String,
}

/// Outcome returned from `show_context_menu` to handle frontend actions.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ContextMenuResult {
    pub action: Option<String>,
    pub target: Option<String>,
    pub invoked_native: bool,
}

/// Extracted Windows Shell context menu item rendered asynchronously inside custom menus.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShellMenuItem {
    pub id: u32,
    pub label: String,
    pub icon: Option<String>,
    pub disabled: bool,
    pub separator: bool,
    pub children: Vec<ShellMenuItem>,
}

/// Response returned from `query_shell_menu` holding the active session token and items.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShellMenuResponse {
    pub session_id: u64,
    pub items: Vec<ShellMenuItem>,
}

/// Active view mode for directory entries persisted in settings.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum ViewMode {
    #[default]
    Details,
    Grid96,
    Grid192,
}

fn default_true() -> bool {
    true
}

/// Persisted first-run / banner prompt decision for default-explorer integration.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum DefaultExplorerPrompt {
    #[default]
    Unasked,
    Snoozed,
    Dismissed,
}

/// User-configurable Explorer view and visibility preferences persisted to `%APPDATA%/luna/settings.json`.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_true")]
    pub show_hidden: bool,
    #[serde(default = "default_true")]
    pub show_extensions: bool,
    #[serde(default)]
    pub view_mode: ViewMode,
    #[serde(default)]
    pub preview_open: bool,
    #[serde(default)]
    pub default_explorer_prompt: DefaultExplorerPrompt,
    #[serde(default)]
    pub default_explorer_snooze_until: i64,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            show_hidden: true,
            show_extensions: true,
            view_mode: ViewMode::Details,
            preview_open: false,
            default_explorer_prompt: DefaultExplorerPrompt::Unasked,
            default_explorer_snooze_until: 0,
        }
    }
}

/// Serialized navigation snapshot for a single explorer tab.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TabSnapshot {
    pub path: String,
    #[serde(default)]
    pub history: Vec<String>,
    #[serde(default)]
    pub history_index: isize,
    #[serde(default)]
    pub sort_key: String,
    #[serde(default)]
    pub sort_dir: String,
}

/// Workspace tab session persisted to `%APPDATA%/luna/session.json`.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppSession {
    #[serde(default)]
    pub active_index: usize,
    #[serde(default)]
    pub tabs: Vec<TabSnapshot>,
}

/// Structured preview payload returned by `read_preview`.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PreviewData {
    #[serde(rename_all = "camelCase")]
    Text {
        content: String,
        lines: usize,
        truncated: bool,
        size: u64,
        modified: i64,
    },
    #[serde(rename_all = "camelCase")]
    Media {
        media_type: String,
        path: String,
        mime: String,
        size: u64,
        modified: i64,
    },
    #[serde(rename_all = "camelCase")]
    Meta {
        is_dir: bool,
        size: u64,
        modified: i64,
        ext: String,
        reason: String,
    },
}

/// Single ranked search hit returned by the `search` command.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub name: String,
    pub path: String,
    pub parent_dir: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: i64,
    pub ext: String,
    pub score: u32,
}

/// Structured result payload returned by the `search` command.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub hits: Vec<SearchHit>,
    pub admin_required: bool,
    pub searched_scope: Option<String>,
}
