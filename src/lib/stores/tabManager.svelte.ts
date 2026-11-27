import { getSession, setSession, type AppSession, type TabSnapshot } from '../api';
import { normalizeDisplayPath, tabTitleFromPath } from '../utils/format';
import type { ExplorerStore } from './tabs.svelte';

export const HOME_TAB_PATH = 'luna://home';

export interface TabItem {
  id: string;
  title: string;
  snapshot: TabSnapshot;
}

export interface SessionTransport {
  load(): Promise<AppSession>;
  save(session: AppSession): Promise<void>;
}

const defaultSessionTransport: SessionTransport = {
  load: getSession,
  save: setSession,
};

/** Manages multiple explorer tabs with per-tab navigation history and debounced session persistence. */
export function createTabManager(
  explorer: ExplorerStore,
  fallbackTitle = 'Drives',
  transport: SessionTransport = defaultSessionTransport,
) {
  let nextId = 1;
  let tabs = $state<TabItem[]>([
    {
      id: 'tab-1',
      title: fallbackTitle,
      snapshot: { path: '', history: [], historyIndex: -1, sortKey: 'name', sortDir: 'asc' },
    },
  ]);
  let activeTabId = $state('tab-1');
  let sessionReady = false;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;

  function makeTab(snap: TabSnapshot): TabItem {
    nextId += 1;
    return {
      id: `tab-${nextId}`,
      title: tabTitleFromPath(snap.path, fallbackTitle),
      snapshot: snap,
    };
  }

  function snapshotActive() {
    const snap = explorer.getSnapshot();
    tabs = tabs.map((t) =>
      t.id === activeTabId ? { ...t, title: tabTitleFromPath(snap.path, fallbackTitle), snapshot: snap } : t,
    );
  }

  function persistSession() {
    if (!sessionReady) return;
    if (saveTimer !== undefined) clearTimeout(saveTimer);
    const activeIdx = Math.max(0, tabs.findIndex((t) => t.id === activeTabId));
    const payload: AppSession = {
      activeIndex: activeIdx,
      tabs: tabs.map((t) => (t.id === activeTabId ? explorer.getSnapshot() : t.snapshot)),
    };
    saveTimer = setTimeout(() => {
      saveTimer = undefined;
      void transport.save(payload).catch(() => {});
    }, 250);
  }

  function switchTo(targetId: string) {
    if (targetId === activeTabId) return;
    snapshotActive();
    const target = tabs.find((t) => t.id === targetId);
    if (!target) return;
    activeTabId = target.id;
    void explorer.restoreSnapshot(target.snapshot);
    persistSession();
  }

  return {
    get tabs() { return tabs; },
    get activeTabId() { return activeTabId; },
    async initFromSession(): Promise<boolean> {
      try {
        const s = await transport.load();
        if (s.tabs.length > 0) {
          const validTabs = s.tabs.map((snap) => makeTab(snap));
          const active = validTabs[Math.min(Math.max(0, s.activeIndex), validTabs.length - 1)];
          tabs = validTabs;
          activeTabId = active.id;
          sessionReady = true;
          await explorer.restoreSnapshot(active.snapshot);
          return Boolean(active.snapshot.path);
        }
      } catch {
        // Fall back to fresh single tab.
      }
      sessionReady = true;
      return false;
    },
    syncFromExplorer() {
      snapshotActive();
      persistSession();
    },
    openTab(rawPath?: string) {
      snapshotActive();
      const isHome = rawPath?.trim().toLowerCase() === HOME_TAB_PATH;
      const targetPath = isHome ? '' : normalizeDisplayPath(rawPath ?? explorer.path);
      const tab = makeTab({
        path: targetPath,
        history: targetPath ? [targetPath] : [],
        historyIndex: targetPath ? 0 : -1,
        sortKey: explorer.sortKey,
        sortDir: explorer.sortDir,
      });
      tabs = [...tabs, tab];
      activeTabId = tab.id;
      void explorer.restoreSnapshot(tab.snapshot);
      persistSession();
    },
    closeTab(id: string) {
      if (tabs.length <= 1) return;
      const idx = tabs.findIndex((t) => t.id === id);
      if (idx < 0) return;
      if (id === activeTabId) snapshotActive();
      const nextTabs = tabs.filter((t) => t.id !== id);
      tabs = nextTabs;
      if (id === activeTabId) {
        const nextActive = nextTabs[Math.min(idx, nextTabs.length - 1)];
        activeTabId = nextActive.id;
        void explorer.restoreSnapshot(nextActive.snapshot);
      }
      persistSession();
    },
    selectTab: switchTo,
    /** Reorders `fromId` tab to `toIndex`, preserving `activeTabId` and persisting session order. */
    moveTab(fromId: string, toIndex: number) {
      const fromIdx = tabs.findIndex((t) => t.id === fromId);
      const target = Math.max(0, Math.min(toIndex, tabs.length - 1));
      if (fromIdx < 0 || fromIdx === target) return;
      const next = [...tabs];
      const [moved] = next.splice(fromIdx, 1);
      next.splice(target, 0, moved);
      tabs = next;
      persistSession();
    },
    nextTab() {
      if (tabs.length <= 1) return;
      const idx = tabs.findIndex((t) => t.id === activeTabId);
      switchTo(tabs[(idx + 1) % tabs.length].id);
    },
    prevTab() {
      if (tabs.length <= 1) return;
      const idx = tabs.findIndex((t) => t.id === activeTabId);
      switchTo(tabs[(idx - 1 + tabs.length) % tabs.length].id);
    },
    dispose() {
      if (saveTimer !== undefined) {
        clearTimeout(saveTimer);
        saveTimer = undefined;
      }
    },
  };
}

export type TabManager = ReturnType<typeof createTabManager>;
