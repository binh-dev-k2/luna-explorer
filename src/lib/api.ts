import { Channel, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export interface FileEntry {
  name: string;
  isDir: boolean;
  size: number;
  modified: number;
  created: number;
  attrs: number;
  ext: string;
}

export interface DirBatch {
  requestId: number;
  entries: FileEntry[];
  done: boolean;
}

export interface DirSizeItem {
  name: string;
  size: number;
  allocated: number;
  files: number;
  folders: number;
  scanning: boolean;
}

export type SizeSource = 'mft' | 'cache' | 'scan';

export interface DirSizeBatch {
  requestId: number;
  items: DirSizeItem[];
  totalSize: number;
  totalAllocated: number;
  totalFiles: number;
  totalFolders: number;
  done: boolean;
  source?: SizeSource;
}

export interface ParsedError {
  code: string;
  message: string;
}

export type DriveKind = 'fixed' | 'removable' | 'network' | 'cdrom' | 'unknown';

export interface DriveInfo {
  letter: string;
  label: string;
  fsType: string;
  total: number;
  free: number;
  kind: DriveKind;
}

export interface QuickAccessItem {
  id: string;
  name: string;
  path: string;
  kind: string;
}

export interface SearchHit {
  name: string;
  path: string;
  parentDir: string;
  isDir: boolean;
  size: number;
  modified: number;
  ext: string;
  score: number;
}

export interface SearchResponse {
  hits: SearchHit[];
  adminRequired: boolean;
  searchedScope: string | null;
}

export interface DirChangeEvent {
  path: string;
  added: FileEntry[];
  removed: string[];
  modified: FileEntry[];
}

export interface ContextMenuLabels {
  copyPath: string;
  openTerminal: string;
  pinFolder: string;
  unpinFolder: string;
  newFolder: string;
}

export interface ContextMenuResult {
  action: string | null;
  target: string | null;
  invokedNative: boolean;
}

export type SortKey =
  | 'name'
  | 'size'
  | 'allocated'
  | 'files'
  | 'folders'
  | 'percent'
  | 'modified'
  | 'ext';
export type SortDirection = 'asc' | 'desc';
export type FileOpKind = 'copy' | 'move' | 'delete' | 'recycle' | 'rename' | 'mkdir' | 'newFile';

const DEFAULT_ERROR_MESSAGE = 'Không thể thực hiện thao tác. Vui lòng thử lại.';
const PATH_ICON_EXTS = new Set(['exe', 'lnk', 'ico']);

export function iconKeyForEntry(
  dir: string,
  entry: Pick<FileEntry, 'name' | 'isDir' | 'ext'>,
): string {
  if (entry.isDir) {
    return '__dir__';
  }
  if (PATH_ICON_EXTS.has(entry.ext)) {
    const cleanDir = dir.endsWith('\\') ? dir : `${dir}\\`;
    return `path:${cleanDir}${entry.name}`;
  }
  return `ext:${entry.ext}`;
}

export function parseAppError(err: unknown): ParsedError {
  if (typeof err === 'string') {
    return { code: 'UNKNOWN', message: err };
  }
  if (err && typeof err === 'object') {
    const record = err as Record<string, unknown>;
    const code =
      typeof record.code === 'string' && record.code.length > 0 ? record.code : 'UNKNOWN';
    const message =
      typeof record.message === 'string' && record.message.length > 0
        ? record.message
        : DEFAULT_ERROR_MESSAGE;
    return { code, message };
  }
  return { code: 'UNKNOWN', message: DEFAULT_ERROR_MESSAGE };
}

export function extractErrorMessage(err: unknown): string {
  return parseAppError(err).message;
}

export async function listDir(
  path: string,
  requestId: number,
  onBatch: (batch: DirBatch) => void,
): Promise<void> {
  const channel = new Channel<DirBatch>();
  channel.onmessage = onBatch;
  await invoke<void>('list_dir', { path, requestId, channel });
}

export async function cancelList(requestId: number): Promise<void> {
  await invoke<void>('cancel_list', { requestId });
}

export async function listDrives(): Promise<DriveInfo[]> {
  return invoke<DriveInfo[]>('list_drives');
}

export async function getIcons(keys: string[]): Promise<Record<string, string>> {
  return invoke<Record<string, string>>('get_icons', { keys });
}

export async function openPath(path: string): Promise<void> {
  await invoke<void>('open_path', { path });
}

export async function fileOp(
  kind: FileOpKind,
  sources: string[],
  dest?: string,
  opId?: number,
): Promise<void> {
  await invoke<void>('file_op', { kind, sources, dest: dest ?? null, opId: opId ?? null });
}

export async function dirSize(
  path: string,
  requestId: number,
  onBatch: (batch: DirSizeBatch) => void,
): Promise<void> {
  const channel = new Channel<DirSizeBatch>();
  channel.onmessage = onBatch;
  await invoke<void>('dir_size', { path, requestId, channel });
}

export async function cancelDirSize(requestId: number): Promise<void> {
  await invoke<void>('cancel_dir_size', { requestId });
}

export async function listQuickAccess(): Promise<QuickAccessItem[]> {
  return invoke<QuickAccessItem[]>('list_quick_access');
}

export async function clipboardCopy(paths: string[], cut: boolean): Promise<void> {
  await invoke<void>('clipboard_copy', { paths, cut });
}

export async function clipboardPaste(dest: string, opId?: number): Promise<number> {
  return invoke<number>('clipboard_paste', { dest, opId: opId ?? null });
}

export async function watchDir(path: string): Promise<void> {
  await invoke<void>('watch_dir', { path });
}

export async function unwatchDir(path?: string): Promise<void> {
  await invoke<void>('unwatch_dir', { path: path ?? null });
}

export async function onDirChanged(cb: (ev: DirChangeEvent) => void): Promise<() => void> {
  return listen<DirChangeEvent>('dir-changed', (event) => cb(event.payload));
}

/** Copies plain text to the Windows clipboard without invoking shell extensions. */
export async function copyText(text: string): Promise<void> {
  return invoke('copy_text', { text });
}

/** Opens Windows Terminal (or PowerShell fallback) in the target directory. */
export async function openTerminal(dir: string): Promise<void> {
  return invoke('open_terminal', { dir });
}

/** Opens the native Windows Properties dialog for a path without building a shell menu. */
export async function openProperties(path: string): Promise<void> {
  return invoke('open_properties', { path });
}

export interface ShellMenuItem {
  id: number;
  label: string;
  icon: string | null;
  disabled: boolean;
  separator: boolean;
  children: ShellMenuItem[];
}

export interface ShellMenuResponse {
  sessionId: number;
  items: ShellMenuItem[];
}

/** Queries Explorer COM/Registry context-menu addons asynchronously for the current menu. */
export async function queryShellMenu(dir: string, names: string[]): Promise<ShellMenuResponse> {
  return invoke<ShellMenuResponse>('query_shell_menu', { dir, names });
}

/** Executes a shell addon item returned by `queryShellMenu`. */
export async function invokeShellMenuItem(sessionId: number, cmdId: number): Promise<void> {
  return invoke('invoke_shell_menu_item', { sessionId, cmdId });
}

/** Releases an active backend shell context-menu session without executing an item. */
export async function closeShellMenu(sessionId: number): Promise<void> {
  return invoke('close_shell_menu', { sessionId });
}

export type ViewMode = 'details' | 'grid96' | 'grid192';

export interface AppSettings {
  showHidden: boolean;
  showExtensions: boolean;
  viewMode: ViewMode;
  previewOpen: boolean;
}

export interface TabSnapshot {
  path: string;
  history: string[];
  historyIndex: number;
  sortKey: string;
  sortDir: string;
}

export interface AppSession {
  activeIndex: number;
  tabs: TabSnapshot[];
}

export type PreviewData =
  | { kind: 'text'; content: string; lines: number; truncated: boolean; size: number; modified: number }
  | { kind: 'media'; mediaType: 'image' | 'pdf' | 'video' | 'audio'; path: string; mime: string; size: number; modified: number }
  | { kind: 'meta'; isDir: boolean; size: number; modified: number; ext: string; reason: string };

/** Builds a streaming `luna-preview` protocol URL for local image, PDF, video, and audio preview. */
export function previewMediaUrl(path: string): string {
  return `http://luna-preview.localhost/?path=${encodeURIComponent(path)}`;
}

/** Extracts or fetches cached thumbnail PNG data URL for a file or folder. */
export async function getThumbnail(
  path: string,
  size: number,
  modified: number,
  fileSize: number,
): Promise<string | null> {
  return invoke<string | null>('get_thumbnail', { path, size, modified, fileSize });
}

/** Reads structured preview payload (or up to 5000 lines of text) for `path`. */
export async function readPreview(path: string): Promise<PreviewData> {
  return invoke<PreviewData>('read_preview', { path });
}

/** Loads persisted application settings from `%APPDATA%/luna/settings.json`. */
export async function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>('get_settings');
}

/** Persists application settings to `%APPDATA%/luna/settings.json`. */
export async function setSettings(settings: AppSettings): Promise<void> {
  return invoke('set_settings', { settings });
}

/** Loads persisted workspace tab session from `%APPDATA%/luna/session.json`. */
export async function getSession(): Promise<AppSession> {
  return invoke<AppSession>('get_session');
}

/** Persists workspace tab session to `%APPDATA%/luna/session.json`. */
export async function setSession(session: AppSession): Promise<void> {
  return invoke('set_session', { session });
}

/** Searches files and folders via `$MFT` (scoped or across all NTFS drives) with current-dir fallback. */
export async function searchFiles(
  query: string,
  scope?: string,
  fallbackDir?: string,
): Promise<SearchResponse> {
  return invoke<SearchResponse>('search', {
    query,
    scope: scope ?? null,
    fallbackDir: fallbackDir ?? null,
  });
}

export interface DefaultExplorerStatus {
  enabled: boolean;
  debugBlocked: boolean;
  stalePathDetected: boolean;
  registeredCommand: string | null;
  currentExe: string;
}

/** Checks HKCU Directory & Drive default-explorer registration status. */
export async function getDefaultExplorerStatus(): Promise<DefaultExplorerStatus> {
  return invoke<DefaultExplorerStatus>('get_default_explorer_status');
}

/** Registers (release only) or reverts Luna Explorer by restoring backed-up HKCU values. */
export async function setDefaultExplorer(enabled: boolean): Promise<DefaultExplorerStatus> {
  return invoke<DefaultExplorerStatus>('set_default_explorer', { enabled });
}

/** Takes the optional folder path passed on cold launch, clearing it once consumed. */
export async function takeInitialOpenPath(): Promise<string | null> {
  return invoke<string | null>('take_initial_open_path');
}

/** Subscribes to folder paths forwarded by secondary app instances. */
export async function onOpenFolderTab(cb: (dir: string) => void): Promise<() => void> {
  return listen<string>('open-folder-tab', (event) => cb(event.payload));
}

export async function showContextMenu(
  dir: string,
  names: string[],
  x: number,
  y: number,
  isPinned: boolean,
  labels: ContextMenuLabels,
): Promise<ContextMenuResult> {
  return invoke<ContextMenuResult>('show_context_menu', {
    dir,
    names,
    x,
    y,
    isPinned,
    labels,
  });
}
