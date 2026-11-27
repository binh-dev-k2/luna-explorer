import { getCurrentWindow } from '@tauri-apps/api/window';
import { untrack } from 'svelte';
import { onDirChanged, onOpenFolderTab, unwatchDir, watchDir } from '../api';
import { onFileOpProgress, type FileOpProgressEvent } from '../apiOps';
import { createAutoResort, SIZE_SORT_KEYS } from './autoSort';
import type { SelectionStore } from './selection.svelte';
import type { SettingsStore } from './settings.svelte';
import type { SizeStore } from './sizes.svelte';
import type { TabManager } from './tabManager.svelte';
import type { ExplorerStore } from './tabs.svelte';

/** Syncs native Win32 directory watch subscription with the currently open path. */
export function syncWatchedPath(path: string): void {
  if (path) void watchDir(path).catch(() => {});
  else void unwatchDir().catch(() => {});
}

/** Attaches directory-change, external drag-drop, op progress, and unload listeners for workspace lifecycle. */
export function bindWorkspaceListeners(opts: {
  explorer: ExplorerStore;
  sizes: SizeStore;
  onDragging: (over: boolean) => void;
  onDropFiles: (paths: string[]) => void;
  onOpenFolderTab?: (dir: string) => void;
  onFileOpProgress?: (ev: FileOpProgressEvent) => void;
  onDispose: () => void;
}): () => void {
  let disposed = false;
  let unlistenWatch: (() => void) | undefined;
  let unlistenDrag: (() => void) | undefined;
  let unlistenOpenTab: (() => void) | undefined;
  let unlistenFileOp: (() => void) | undefined;
  const onUnload = () => { void opts.sizes.stop(); void unwatchDir(); };
  window.addEventListener('beforeunload', onUnload);

  void onDirChanged((ev) => {
    if (opts.explorer.applyDiff(ev, opts.sizes.snapshot())) opts.sizes.scheduleStart(ev.path, 300, { preserve: true });
  }).then((fn) => (disposed ? fn() : (unlistenWatch = fn))).catch(() => {});

  if (opts.onOpenFolderTab) {
    const handler = opts.onOpenFolderTab;
    void onOpenFolderTab((dir) => handler(dir)).then((fn) => (disposed ? fn() : (unlistenOpenTab = fn))).catch(() => {});
  }
  if (opts.onFileOpProgress) {
    const handler = opts.onFileOpProgress;
    void onFileOpProgress((ev) => handler(ev)).then((fn) => (disposed ? fn() : (unlistenFileOp = fn))).catch(() => {});
  }
  void getCurrentWindow().onDragDropEvent((ev) => {
    if (ev.payload.type === 'enter' || ev.payload.type === 'over') opts.onDragging(true);
    else if (ev.payload.type === 'leave') opts.onDragging(false);
    else if (ev.payload.type === 'drop') opts.onDropFiles(ev.payload.paths);
  }).then((fn) => (disposed ? fn() : (unlistenDrag = fn))).catch(() => {});

  return () => {
    disposed = true;
    unlistenWatch?.();
    unlistenDrag?.();
    unlistenOpenTab?.();
    unlistenFileOp?.();
    window.removeEventListener('beforeunload', onUnload);
    opts.onDispose();
    void opts.sizes.stop();
    void unwatchDir();
  };
}

export interface WorkspaceEffectsDeps {
  explorer: ExplorerStore;
  sizes: SizeStore;
  selection: SelectionStore;
  settings: SettingsStore;
  tabManager: TabManager;
  autoResort: ReturnType<typeof createAutoResort>;
  getRenamingIndex: () => number | null;
  cancelRename: () => void;
}

/** Binds reactive workspace side-effects (watch sync, size auto-scan, resort, visibility, tab sync). */
export function bindWorkspaceEffects(deps: WorkspaceEffectsDeps): void {
  const { explorer, sizes, selection, settings, tabManager, autoResort } = deps;
  let loadSeq = 0;
  let prevStatus = '';
  let lastScannedKey = '';

  $effect(() => {
    const p = explorer.path;
    syncWatchedPath(p);
    untrack(() => {
      loadSeq += 1;
      if (!p) lastScannedKey = '';
      autoResort.cancel();
      selection.clear();
      deps.cancelRename();
      sizes.clear();
    });
  });

  $effect(() => {
    const [st, p] = [explorer.status, explorer.path];
    untrack(() => {
      if (st === 'loading' && prevStatus !== 'loading') { loadSeq += 1; sizes.clear(); }
      prevStatus = st;
      if (st === 'ready' && p) {
        const key = `${loadSeq}:${p}`;
        if (key !== lastScannedKey) { lastScannedKey = key; sizes.scheduleStart(p, 120); }
      }
    });
  });

  $effect(() => {
    const [revision, done, scanning, status, sortKey] = [
      sizes.revision, sizes.done, sizes.scanning, explorer.status, explorer.sortKey,
    ];
    untrack(() => autoResort.sync({
      revision, done, scanning, status, sortKey,
      renaming: deps.getRenamingIndex() !== null, hasSelection: selection.count > 0,
      canLiveResort: () =>
        deps.getRenamingIndex() === null && selection.count === 0 &&
        explorer.status === 'ready' && SIZE_SORT_KEYS.has(explorer.sortKey),
      getSnapshot: () => sizes.snapshot(), onResort: (snap) => explorer.resort(snap),
    }));
  });

  $effect(() => {
    const show = settings.showHidden;
    untrack(() => explorer.setShowHidden(show, sizes.snapshot()));
  });

  $effect(() => {
    void explorer.path; void explorer.sortKey; void explorer.sortDir;
    untrack(() => tabManager.syncFromExplorer());
  });
}
