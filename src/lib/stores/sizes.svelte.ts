import {
  cancelDirSize,
  dirSize,
  type DirSizeBatch,
  type DirSizeItem,
  type SizeSource,
} from '../api';

export interface SizeTransport {
  dirSize: typeof dirSize;
  cancelDirSize: typeof cancelDirSize;
}

const defaultTransport: SizeTransport = {
  dirSize,
  cancelDirSize,
};

interface StagedTotals {
  totalSize: number;
  totalAllocated: number;
  totalFiles: number;
  totalFolders: number;
  source: SizeSource | null;
  done: boolean;
}

export function createSizeStore(transport: SizeTransport = defaultTransport) {
  const itemsMap = new Map<string, DirSizeItem>();
  let revision = $state(0);
  let totalSize = $state(0);
  let totalAllocated = $state(0);
  let totalFiles = $state(0);
  let totalFolders = $state(0);
  let scanning = $state(false);
  let done = $state(false);
  let source = $state<SizeSource | null>(null);

  let nextRequestId = 0;
  let activeRequestId = 0;
  let revCounter = 0;
  let activeScanning = false;
  let lastPath = '';
  let preserveActive = false;
  let stagedItems: Map<string, DirSizeItem> | null = null;
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let rafId: number | null = null;
  let staged: StagedTotals | null = null;

  function bumpRevision(): void {
    revCounter += 1;
    revision = revCounter;
  }

  function setScanning(value: boolean): void {
    activeScanning = value;
    scanning = value;
  }

  function clearDebounce(): void {
    if (debounceTimer !== null) {
      clearTimeout(debounceTimer);
      debounceTimer = null;
    }
  }

  function clearRaf(): void {
    if (rafId !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(rafId);
    }
    rafId = null;
  }

  function cancelActive(): Promise<void> {
    const prevId = activeRequestId;
    activeRequestId = 0;
    if (prevId > 0 && activeScanning) {
      return transport.cancelDirSize(prevId).catch(() => {});
    }
    return Promise.resolve();
  }

  function resetTotals(): void {
    clearRaf();
    staged = null;
    itemsMap.clear();
    totalSize = 0;
    totalAllocated = 0;
    totalFiles = 0;
    totalFolders = 0;
    source = null;
    done = false;
  }

  function flushStaged(): void {
    clearRaf();
    if (!staged) {
      return;
    }
    const next = staged;
    staged = null;
    totalSize = next.totalSize;
    totalAllocated = next.totalAllocated;
    totalFiles = next.totalFiles;
    totalFolders = next.totalFolders;
    source = next.source;
    if (next.done) {
      setScanning(false);
      done = true;
    }
    bumpRevision();
  }

  function handleBatch(batch: DirSizeBatch): void {
    if (batch.requestId !== activeRequestId) {
      return;
    }
    for (const item of batch.items) {
      itemsMap.set(item.name, item);
      if (preserveActive && stagedItems) {
        stagedItems.set(item.name, item);
      }
    }
    if (batch.done && preserveActive && stagedItems) {
      itemsMap.clear();
      for (const [k, v] of stagedItems) itemsMap.set(k, v);
      stagedItems = null;
      preserveActive = false;
    }
    staged = {
      totalSize: batch.totalSize,
      totalAllocated: batch.totalAllocated,
      totalFiles: batch.totalFiles,
      totalFolders: batch.totalFolders,
      source: batch.source ?? null,
      done: batch.done,
    };
    if (batch.done || typeof requestAnimationFrame !== 'function') {
      flushStaged();
      return;
    }
    if (rafId === null) {
      const reqId = activeRequestId;
      rafId = requestAnimationFrame(() => {
        rafId = null;
        if (reqId === activeRequestId) {
          flushStaged();
        }
      });
    }
  }

  async function start(path: string, opts?: { preserve?: boolean }): Promise<void> {
    clearDebounce();
    if (!path.trim()) {
      return;
    }
    void cancelActive();
    nextRequestId += 1;
    const reqId = nextRequestId;
    activeRequestId = reqId;
    const normPath = path.trim().toLowerCase();
    const preserve = Boolean(opts?.preserve || (normPath === lastPath && itemsMap.size > 0));
    lastPath = normPath;
    if (preserve) {
      clearRaf();
      staged = null;
      preserveActive = true;
      stagedItems = new Map();
      done = false;
    } else {
      resetTotals();
      preserveActive = false;
      stagedItems = null;
    }
    setScanning(true);
    bumpRevision();
    try {
      await transport.dirSize(path, reqId, handleBatch);
      if (reqId === activeRequestId && activeScanning) {
        flushStaged();
        setScanning(false);
      }
    } catch {
      if (reqId === activeRequestId) {
        clearRaf();
        staged = null;
        preserveActive = false;
        stagedItems = null;
        setScanning(false);
      }
    }
  }

  function scheduleStart(path: string, delayMs = 120, opts?: { preserve?: boolean }): void {
    clearDebounce();
    if (!path.trim()) {
      return;
    }
    debounceTimer = setTimeout(() => {
      debounceTimer = null;
      void start(path, opts);
    }, delayMs);
  }

  function stop(): Promise<void> {
    clearDebounce();
    if (activeRequestId > 0) {
      flushStaged();
    } else {
      clearRaf();
    }
    const pendingCancel = cancelActive();
    setScanning(false);
    return pendingCancel;
  }

  function clear(): void {
    clearDebounce();
    void cancelActive();
    lastPath = '';
    preserveActive = false;
    stagedItems = null;
    resetTotals();
    setScanning(false);
    bumpRevision();
  }

  function renameEntry(oldName: string, newName: string): void {
    const existing = itemsMap.get(oldName);
    if (!existing) return;
    itemsMap.delete(oldName);
    itemsMap.set(newName, { ...existing, name: newName });
    bumpRevision();
  }

  function removeEntries(names: readonly string[]): void {
    if (names.length === 0) return;
    const drop = new Set(names.map((n) => n.toLowerCase()));
    let deltaSize = 0;
    let deltaAlloc = 0;
    let changed = false;
    for (const [k, item] of Array.from(itemsMap.entries())) {
      if (!drop.has(k.toLowerCase())) continue;
      itemsMap.delete(k);
      deltaSize += item.size;
      deltaAlloc += item.allocated;
      changed = true;
    }
    if (!changed) return;
    totalSize = Math.max(0, totalSize - deltaSize);
    totalAllocated = Math.max(0, totalAllocated - deltaAlloc);
    bumpRevision();
  }

  return {
    get revision(): number { return revision; },
    get totalSize(): number { return totalSize; },
    get totalAllocated(): number { return totalAllocated; },
    get totalFiles(): number { return totalFiles; },
    get totalFolders(): number { return totalFolders; },
    get scanning(): boolean { return scanning; },
    get done(): boolean { return done; },
    get source(): SizeSource | null { return source; },
    start,
    scheduleStart,
    stop,
    clear,
    renameEntry,
    removeEntries,
    get(name: string): DirSizeItem | undefined {
      void revision;
      return itemsMap.get(name);
    },
    snapshot(): ReadonlyMap<string, DirSizeItem> {
      void revision;
      return itemsMap;
    },
    percentOf(name: string, entrySize: number, isDir: boolean): number {
      void revision;
      if (totalSize <= 0) {
        return 0;
      }
      const bytes = isDir ? (itemsMap.get(name)?.size ?? 0) : entrySize;
      return bytes <= 0 ? 0 : Math.min(100, (bytes / totalSize) * 100);
    },
  };
}

export type SizeStore = ReturnType<typeof createSizeStore>;
