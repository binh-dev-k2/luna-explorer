import { afterEach, describe, expect, it, vi } from 'vitest';
import type { DirTransport } from './tabs.svelte';
import { createExplorerStore } from './tabs.svelte';
import { createTabManager, HOME_TAB_PATH } from './tabManager.svelte';

function makeMockExplorer(onListDir = vi.fn()) {
  const transport: DirTransport = {
    listDir: async (path, requestId, onBatch) => {
      onListDir(path);
      onBatch({ requestId, entries: [], done: true });
    },
    cancelList: async () => {},
  };
  return createExplorerStore(transport);
}

describe('createTabManager', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('restores saved session, switches tabs with independent history, and persists changes', async () => {
    vi.useFakeTimers();
    const save = vi.fn().mockResolvedValue(undefined);
    const explorer = makeMockExplorer();
    const manager = createTabManager(explorer, 'Drives', {
      load: async () => ({
        activeIndex: 1,
        tabs: [
          { path: 'C:\\Windows', history: ['C:\\', 'C:\\Windows'], historyIndex: 1, sortKey: 'name', sortDir: 'asc' },
          { path: 'D:\\Projects', history: ['D:\\Projects'], historyIndex: 0, sortKey: 'size', sortDir: 'desc' },
        ],
      }),
      save,
    });

    const restored = await manager.initFromSession();
    expect(restored).toBe(true);
    expect(manager.tabs).toHaveLength(2);
    expect(explorer.path).toBe('D:\\Projects');
    expect(explorer.sortKey).toBe('size');

    manager.prevTab();
    expect(explorer.path).toBe('C:\\Windows');
    expect(explorer.canGoBack).toBe(true);

    manager.openTab('E:\\Docs');
    expect(manager.tabs).toHaveLength(3);
    expect(explorer.path).toBe('E:\\Docs');

    manager.moveTab(manager.tabs[0].id, 2);
    expect(manager.tabs.map((t) => t.snapshot.path)).toEqual([
      'D:\\Projects',
      'E:\\Docs',
      'C:\\Windows',
    ]);
    expect(explorer.path).toBe('E:\\Docs');

    manager.moveTab(manager.tabs[2].id, 0);
    expect(manager.tabs.map((t) => t.snapshot.path)).toEqual([
      'C:\\Windows',
      'D:\\Projects',
      'E:\\Docs',
    ]);

    manager.closeTab(manager.activeTabId);
    expect(manager.tabs).toHaveLength(2);

    vi.advanceTimersByTime(300);
    expect(save).toHaveBeenCalled();
    manager.dispose();
  });

  it('opens a Home/Drives tab with empty path for luna://home without calling listDir', async () => {
    const listSpy = vi.fn();
    const explorer = makeMockExplorer(listSpy);
    const manager = createTabManager(explorer, 'Drives', {
      load: async () => ({
        activeIndex: 0,
        tabs: [{ path: 'C:\\Windows', history: ['C:\\Windows'], historyIndex: 0, sortKey: 'name', sortDir: 'asc' }],
      }),
      save: async () => {},
    });

    await manager.initFromSession();
    expect(listSpy).toHaveBeenCalledTimes(1);

    manager.openTab(HOME_TAB_PATH);
    expect(manager.tabs).toHaveLength(2);
    expect(manager.tabs[1].snapshot.path).toBe('');
    expect(manager.tabs[1].title).toBe('Drives');
    expect(explorer.path).toBe('');
    expect(listSpy).toHaveBeenCalledTimes(1);
    manager.dispose();
  });
});
