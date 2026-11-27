import { listQuickAccess, type QuickAccessItem } from '../api';
import { normalizeDisplayPath } from '../utils/format';

export interface PinnedFolder {
  path: string;
  name: string;
}

const PINNED_KEY = 'luna.pinnedFolders';
const SIDEBAR_OPEN_KEY = 'luna.sidebarOpen';

function readStorage(key: string): string | null {
  if (typeof window === 'undefined' || typeof localStorage === 'undefined') {
    return null;
  }
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStorage(key: string, value: string): void {
  if (typeof window === 'undefined' || typeof localStorage === 'undefined') {
    return;
  }
  try {
    localStorage.setItem(key, value);
  } catch {
    // Ignore restricted storage errors.
  }
}

function folderLeafName(normPath: string): string {
  const trimmed = normPath.replace(/\\+$/, '');
  if (!trimmed) return normPath;
  if (/^[A-Za-z]:$/.test(trimmed)) return `${trimmed}\\`;
  const idx = trimmed.lastIndexOf('\\');
  return idx >= 0 ? trimmed.slice(idx + 1) : trimmed;
}

function readInitialPinned(): PinnedFolder[] {
  const raw = readStorage(PINNED_KEY);
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    const seen = new Set<string>();
    const out: PinnedFolder[] = [];
    for (const item of parsed) {
      if (!item || typeof item.path !== 'string') continue;
      const norm = normalizeDisplayPath(item.path);
      const key = norm.toLowerCase();
      if (!norm || seen.has(key)) continue;
      seen.add(key);
      const name = typeof item.name === 'string' && item.name.trim() ? item.name.trim() : folderLeafName(norm);
      out.push({ path: norm, name });
    }
    return out;
  } catch {
    return [];
  }
}

function readInitialSidebarOpen(): boolean {
  const saved = readStorage(SIDEBAR_OPEN_KEY);
  return saved === null ? true : saved === 'true';
}

/** Manages Windows Known Folders, user-pinned folders, and sidebar collapse state. */
export function createPinsStore(fetchQuickAccess: () => Promise<QuickAccessItem[]> = listQuickAccess) {
  let quickAccess = $state<QuickAccessItem[]>([]);
  let quickLoading = $state(false);
  let quickError = $state<unknown>(null);
  let pinned = $state<PinnedFolder[]>(readInitialPinned());
  let sidebarOpen = $state<boolean>(readInitialSidebarOpen());

  function persistPinned(next: PinnedFolder[]): void {
    pinned = next;
    writeStorage(PINNED_KEY, JSON.stringify(next));
  }

  function isPinned(rawPath: string): boolean {
    const norm = normalizeDisplayPath(rawPath).toLowerCase();
    return Boolean(norm) && pinned.some((p) => p.path.toLowerCase() === norm);
  }

  function pin(rawPath: string): void {
    const norm = normalizeDisplayPath(rawPath);
    if (!norm || isPinned(norm)) return;
    persistPinned([...pinned, { path: norm, name: folderLeafName(norm) }]);
  }

  function unpin(rawPath: string): void {
    const norm = normalizeDisplayPath(rawPath).toLowerCase();
    if (!norm) return;
    const next = pinned.filter((p) => p.path.toLowerCase() !== norm);
    if (next.length !== pinned.length) persistPinned(next);
  }

  function togglePin(rawPath: string): void {
    if (isPinned(rawPath)) unpin(rawPath);
    else pin(rawPath);
  }

  function setSidebarOpen(open: boolean): void {
    sidebarOpen = open;
    writeStorage(SIDEBAR_OPEN_KEY, String(open));
  }

  async function loadQuickAccess(): Promise<void> {
    quickLoading = true;
    quickError = null;
    try {
      quickAccess = await fetchQuickAccess();
    } catch (err) {
      quickError = err;
    } finally {
      quickLoading = false;
    }
  }

  return {
    get quickAccess() { return quickAccess; },
    get quickLoading() { return quickLoading; },
    get quickError() { return quickError; },
    get pinned() { return pinned; },
    get sidebarOpen() { return sidebarOpen; },
    isPinned,
    pin,
    unpin,
    togglePin,
    setSidebarOpen,
    toggleSidebar() { setSidebarOpen(!sidebarOpen); },
    loadQuickAccess,
  };
}

export type PinsStore = ReturnType<typeof createPinsStore>;
