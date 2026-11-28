import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { FileOpKind } from './api';
import type { ThemeMode } from './stores/theme.svelte';

export type FileOpPhase = 'preparing' | 'running' | 'done' | 'cancelled';

export type DefaultExplorerPolicy = 'userChoice' | 'forceEnabled' | 'forceDisabled';

export type DefaultExplorerState =
  | 'enabled'
  | 'disabled'
  | 'hijacked'
  | 'stalePath'
  | 'policyDisabled'
  | 'policyEnabled';

export interface DefaultExplorerStatus {
  enabled: boolean;
  debugBlocked: boolean;
  stalePathDetected: boolean;
  registeredCommand: string | null;
  currentExe: string;
  state: DefaultExplorerState;
  policy: DefaultExplorerPolicy;
}

/** Checks HKCU Directory, Drive & Win+E CLSID registration state plus active policy. */
export async function getDefaultExplorerStatus(): Promise<DefaultExplorerStatus> {
  return invoke<DefaultExplorerStatus>('get_default_explorer_status');
}

/** Registers (release only) or reverts Luna Explorer by restoring backed-up HKCU values. */
export async function setDefaultExplorer(enabled: boolean): Promise<DefaultExplorerStatus> {
  return invoke<DefaultExplorerStatus>('set_default_explorer', { enabled });
}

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
