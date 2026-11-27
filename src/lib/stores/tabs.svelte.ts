import {
  cancelList,
  extractErrorMessage,
  listDir,
  type DirBatch,
  type DirChangeEvent,
  type DirSizeItem,
  type FileEntry,
  type SortDirection,
  type SortKey,
  type TabSnapshot,
} from '../api';
import { normalizeDisplayPath, parentPath, sortEntries } from '../utils/format';

const FILE_ATTRIBUTE_HIDDEN = 0x2;
const VALID_SORT_KEYS = new Set<SortKey>([
  'name',
  'modified',
  'ext',
  'size',
  'allocated',
  'files',
  'folders',
  'percent',
]);

export interface DirTransport {
  listDir(path: string, requestId: number, onBatch: (batch: DirBatch) => void): Promise<void>;
  cancelList(requestId: number): Promise<void>;
}

export type ViewStatus = 'idle' | 'loading' | 'error' | 'ready';

const defaultTransport: DirTransport = {
  listDir,
  cancelList,
};

export function createExplorerStore(transport: DirTransport = defaultTransport) {
  let path = $state('');
  let entries = $state.raw<FileEntry[]>([]);
  let status = $state<ViewStatus>('idle');
  let refreshing = $state(false);
  let error = $state<string | null>(null);
  let sortKey = $state<SortKey>('name');
  let sortDir = $state<SortDirection>('asc');
  let showHidden = $state(true);
  let loadedCount = $state(0);
  let firstBatchMs = $state<number | null>(null);
  let totalLoadMs = $state<number | null>(null);
  let history = $state<string[]>([]);
  let historyIndex = $state(-1);

  let rawEntries: FileEntry[] = [];
  let activeRequestId = 0;
  let lastSizeMap: ReadonlyMap<string, DirSizeItem> | undefined = undefined;

  function applySortAndVisibility(): void {
    const visible = showHidden
      ? rawEntries
      : rawEntries.filter((e) => (e.attrs & FILE_ATTRIBUTE_HIDDEN) === 0);
    loadedCount = visible.length;
    entries = sortEntries(visible, sortKey, sortDir, lastSizeMap);
  }

  const canGoBack = $derived(historyIndex > 0);
  const canGoForward = $derived(historyIndex >= 0 && historyIndex < history.length - 1);
  const canGoUp = $derived(parentPath(path) !== null);

  function cancelActiveRequest(): void {
    if (activeRequestId > 0) {
      void transport.cancelList(activeRequestId).catch(() => {});
    }
  }

  function recordHistory(target: string): void {
    if (historyIndex >= 0 && history[historyIndex] === target) {
      return;
    }
    history = [...history.slice(0, historyIndex + 1), target];
    historyIndex = history.length - 1;
  }

  function resetLoadState(): void {
    rawEntries = [];
    entries = [];
    lastSizeMap = undefined;
    loadedCount = 0;
    error = null;
    firstBatchMs = null;
    totalLoadMs = null;
    status = 'loading';
  }

  function handleBatch(
    batch: DirBatch,
    startedAt: number,
    stateFlag: { gotFirst: boolean },
  ): void {
    if (batch.requestId !== activeRequestId) {
      return;
    }
    if (!stateFlag.gotFirst) {
      stateFlag.gotFirst = true;
      firstBatchMs = Math.round((performance.now() - startedAt) * 10) / 10;
      rawEntries = [...batch.entries];
      if (!batch.done) {
        applySortAndVisibility();
      }
    } else if (batch.entries.length > 0) {
      rawEntries.push(...batch.entries);
    }
    loadedCount = showHidden ? rawEntries.length : loadedCount;

    if (batch.done) {
      applySortAndVisibility();
      totalLoadMs = Math.round((performance.now() - startedAt) * 10) / 10;
      status = 'ready';
    }
  }

  async function loadPath(targetPath: string, pushHistory: boolean, silent = false): Promise<void> {
    const normalized = normalizeDisplayPath(targetPath);
    if (!normalized) {
      return;
    }
    cancelActiveRequest();
    activeRequestId += 1;
    const reqId = activeRequestId;
    const isSilent = silent && status === 'ready' && normalized.toLowerCase() === path.toLowerCase();

    path = normalized;
    if (pushHistory) {
      recordHistory(normalized);
    }
    if (isSilent) {
      refreshing = true;
    } else {
      refreshing = false;
      resetLoadState();
    }

    const startedAt = performance.now();
    const stateFlag = { gotFirst: false, staged: [] as FileEntry[] };

    try {
      await transport.listDir(normalized, reqId, (batch) => {
        if (batch.requestId !== activeRequestId) {
          return;
        }
        if (isSilent) {
          if (batch.entries.length > 0) {
            stateFlag.staged.push(...batch.entries);
          }
          if (batch.done) {
            rawEntries = stateFlag.staged;
            applySortAndVisibility();
            totalLoadMs = Math.round((performance.now() - startedAt) * 10) / 10;
            refreshing = false;
          }
          return;
        }
        handleBatch(batch, startedAt, stateFlag);
      });
    } catch (err) {
      if (reqId !== activeRequestId) {
        return;
      }
      if (isSilent) {
        refreshing = false;
        return;
      }
      rawEntries = [];
      entries = [];
      loadedCount = 0;
      error = extractErrorMessage(err);
      status = 'error';
    }
  }

  return {
    get path() {
      return path;
    },
    get entries() {
      return entries;
    },
    get status() {
      return status;
    },
    get refreshing() {
      return refreshing;
    },
    get error() {
      return error;
    },
    get sortKey() {
      return sortKey;
    },
    get sortDir() {
      return sortDir;
    },
    get loadedCount() {
      return loadedCount;
    },
    get firstBatchMs() {
      return firstBatchMs;
    },
    get totalLoadMs() {
      return totalLoadMs;
    },
    get canGoBack() {
      return canGoBack;
    },
    get canGoForward() {
      return canGoForward;
    },
    get canGoUp() {
      return canGoUp;
    },
    navigate(targetPath: string) {
      return loadPath(targetPath, true);
    },
    refresh(opts?: { silent?: boolean }) {
      if (!path) {
        return Promise.resolve();
      }
      return loadPath(path, false, opts?.silent ?? status === 'ready');
    },
    optimisticRemove(names: readonly string[]) {
      if (names.length === 0 || status !== 'ready') return;
      const drop = new Set(names.map((n) => n.toLowerCase()));
      rawEntries = rawEntries.filter((e) => !drop.has(e.name.toLowerCase()));
      applySortAndVisibility();
    },
    optimisticRename(oldName: string, newName: string) {
      if (!newName || status !== 'ready') return;
      const key = oldName.toLowerCase();
      let changed = false;
      rawEntries = rawEntries.map((e) => {
        if (e.name.toLowerCase() !== key) return e;
        changed = true;
        const dot = e.isDir ? -1 : newName.lastIndexOf('.');
        const ext = e.isDir || dot <= 0 ? '' : newName.slice(dot + 1).toLowerCase();
        return { ...e, name: newName, ext };
      });
      if (changed) applySortAndVisibility();
    },
    optimisticAddEntry(name: string, isDir: boolean) {
      if (!name || status !== 'ready') return;
      const key = name.toLowerCase();
      if (rawEntries.some((e) => e.name.toLowerCase() === key)) return;
      const now = Date.now();
      const dot = isDir ? -1 : name.lastIndexOf('.');
      const ext = isDir || dot <= 0 ? '' : name.slice(dot + 1).toLowerCase();
      rawEntries = [...rawEntries, { name, isDir, size: 0, modified: now, created: now, attrs: isDir ? 0x10 : 0x20, ext }];
      applySortAndVisibility();
    },
    optimisticAddFolder(name: string) {
      this.optimisticAddEntry(name, true);
    },
    goBack() {
      if (!canGoBack) {
        return Promise.resolve();
      }
      historyIndex -= 1;
      return loadPath(history[historyIndex], false);
    },
    goForward() {
      if (!canGoForward) {
        return Promise.resolve();
      }
      historyIndex += 1;
      return loadPath(history[historyIndex], false);
    },
    goUp() {
      const parent = parentPath(path);
      if (!parent) {
        return Promise.resolve();
      }
      return loadPath(parent, true);
    },
    setSort(nextKey: SortKey, sizeMap?: ReadonlyMap<string, DirSizeItem>) {
      if (sizeMap !== undefined) {
        lastSizeMap = sizeMap;
      }
      if (sortKey === nextKey) {
        sortDir = sortDir === 'asc' ? 'desc' : 'asc';
      } else {
        sortKey = nextKey;
        sortDir = 'asc';
      }
      applySortAndVisibility();
    },
    setShowHidden(next: boolean, sizeMap?: ReadonlyMap<string, DirSizeItem>) {
      if (sizeMap !== undefined) {
        lastSizeMap = sizeMap;
      }
      if (showHidden === next) {
        return;
      }
      showHidden = next;
      applySortAndVisibility();
    },
    resort(sizeMap?: ReadonlyMap<string, DirSizeItem>) {
      if (sizeMap !== undefined) {
        lastSizeMap = sizeMap;
      }
      applySortAndVisibility();
    },
    getSnapshot(): TabSnapshot {
      return {
        path,
        history: [...history],
        historyIndex,
        sortKey,
        sortDir,
      };
    },
    restoreSnapshot(snap: TabSnapshot): Promise<void> {
      sortKey = VALID_SORT_KEYS.has(snap.sortKey as SortKey) ? (snap.sortKey as SortKey) : 'name';
      sortDir = snap.sortDir === 'desc' ? 'desc' : 'asc';
      const restoredHistory = snap.history.length > 0 ? [...snap.history] : snap.path ? [snap.path] : [];
      history = restoredHistory;
      historyIndex = restoredHistory.length > 0
        ? Math.max(0, Math.min(snap.historyIndex, restoredHistory.length - 1))
        : -1;
      if (!snap.path) {
        cancelActiveRequest();
        activeRequestId += 1;
        path = '';
        rawEntries = [];
        entries = [];
        loadedCount = 0;
        status = 'idle';
        error = null;
        return Promise.resolve();
      }
      return loadPath(snap.path, false);
    },
    applyDiff(diff: DirChangeEvent, sizeMap?: ReadonlyMap<string, DirSizeItem>): boolean {
      const target = normalizeDisplayPath(diff.path).toLowerCase();
      if (!target || status !== 'ready' || target !== path.toLowerCase()) {
        return false;
      }
      if (diff.added.length === 0 && diff.removed.length === 0 && diff.modified.length === 0) {
        return false;
      }
      const byName = new Map<string, FileEntry>();
      for (const entry of rawEntries) {
        byName.set(entry.name.toLowerCase(), entry);
      }
      for (const name of diff.removed) {
        byName.delete(name.toLowerCase());
      }
      for (const entry of diff.added) {
        byName.set(entry.name.toLowerCase(), entry);
      }
      for (const entry of diff.modified) {
        byName.set(entry.name.toLowerCase(), entry);
      }
      rawEntries = Array.from(byName.values());
      if (sizeMap !== undefined) {
        lastSizeMap = sizeMap;
      }
      applySortAndVisibility();
      return true;
    },
  };
}

export type ExplorerStore = ReturnType<typeof createExplorerStore>;
