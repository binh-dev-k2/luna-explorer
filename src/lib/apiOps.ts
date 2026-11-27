import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { FileOpKind } from './api';
import type { ThemeMode } from './stores/theme.svelte';

export type FileOpPhase = 'preparing' | 'running' | 'done' | 'cancelled';

export interface FileOpProgressEvent {
  opId: number;
  kind: FileOpKind;
  phase: FileOpPhase;
  processedItems: number;
  totalItems: number;
  percent: number;
  currentItem: string | null;
}

/** Requests cancellation for an in-flight bulk `file_op` or `clipboard_paste`. */
export async function cancelFileOp(opId: number): Promise<void> {
  await invoke<void>('cancel_file_op', { opId });
}

/** Subscribes to real-time Win32 `IFileOperation` progress events. */
export async function onFileOpProgress(
  cb: (ev: FileOpProgressEvent) => void,
): Promise<() => void> {
  return listen<FileOpProgressEvent>('file-op-progress', (event) => cb(event.payload));
}

/** Syncs native window/webview background color and reveals the main window once ready. */
export async function showMainWindow(theme: ThemeMode): Promise<void> {
  await invoke<void>('show_main_window', { theme });
}
