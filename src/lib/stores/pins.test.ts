import { afterEach, describe, expect, it, vi } from 'vitest';
import type { QuickAccessItem } from '../api';
import { createPinsStore } from './pins.svelte';

function installStorageMock(initial?: Record<string, string>) {
  const map = new Map<string, string>(Object.entries(initial ?? {}));
  vi.stubGlobal('window', {});
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => map.get(k) ?? null,
    setItem: (k: string, v: string) => {
      map.set(k, v);
    },
  });
  return map;
}

describe('createPinsStore', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('loads Windows Known Folders via transport and captures errors', async () => {
    let fail = true;
    const sample: QuickAccessItem[] = [
      { id: 'desktop', name: 'Desktop', path: 'C:\\Users\\Demo\\Desktop', kind: 'desktop' },
      { id: 'downloads', name: 'Downloads', path: 'C:\\Users\\Demo\\Downloads', kind: 'downloads' },
    ];
    const store = createPinsStore(async () => {
      if (fail) throw new Error('known folder unavailable');
      return sample;
    });

    await store.loadQuickAccess();
    expect(store.quickLoading).toBe(false);
    expect(store.quickError).toBeInstanceOf(Error);
    expect(store.quickAccess).toEqual([]);

    fail = false;
    await store.loadQuickAccess();
    expect(store.quickError).toBeNull();
    expect(store.quickAccess).toEqual(sample);
  });

  it('pins, deduplicates case-insensitively, unpins, and persists in localStorage', () => {
    const storage = installStorageMock();
    const store = createPinsStore(async () => []);

    store.pin('d:/work/luna/');
    expect(store.pinned).toEqual([{ path: 'D:\\work\\luna', name: 'luna' }]);
    expect(store.isPinned('D:\\WORK\\LUNA')).toBe(true);

    // Duplicate differing only by case should be ignored
    store.pin('D:\\WORK\\LUNA');
    expect(store.pinned.length).toBe(1);

    // Reloading reads persisted pins
    const restored = createPinsStore(async () => []);
    expect(restored.pinned).toEqual([{ path: 'D:\\work\\luna', name: 'luna' }]);
    expect(JSON.parse(storage.get('luna.pinnedFolders') ?? '[]')).toHaveLength(1);

    restored.togglePin('d:\\work\\luna');
    expect(restored.pinned).toEqual([]);
    expect(restored.isPinned('D:\\work\\luna')).toBe(false);
  });

  it('persists sidebarOpen toggle preference', () => {
    const storage = installStorageMock({ 'luna.sidebarOpen': 'false' });
    const store = createPinsStore(async () => []);
    expect(store.sidebarOpen).toBe(false);

    store.toggleSidebar();
    expect(store.sidebarOpen).toBe(true);
    expect(storage.get('luna.sidebarOpen')).toBe('true');
  });
});
