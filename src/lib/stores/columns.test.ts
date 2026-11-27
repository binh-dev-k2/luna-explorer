import { afterEach, describe, expect, it, vi } from 'vitest';
import { createColumnsStore } from './columns.svelte';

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

describe('createColumnsStore', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('provides defaults, keeps name locked, and toggles optional columns', () => {
    const store = createColumnsStore();
    expect(store.isVisible('name')).toBe(true);
    expect(store.isVisible('allocated')).toBe(true);

    store.toggle('name');
    expect(store.isVisible('name')).toBe(true);

    store.toggle('allocated');
    expect(store.isVisible('allocated')).toBe(false);
    expect(store.computeLayout(1200).visibleKeys).toEqual([
      'name', 'size', 'files', 'folders', 'percent', 'modified',
    ]);
  });

  it('clamps column widths, resets single width, and persists state', () => {
    const storage = installStorageMock();
    const store = createColumnsStore();

    store.setWidth('size', 165.4);
    expect(store.widthOf('size')).toBe(165);

    store.setWidth('size', 12);
    expect(store.widthOf('size')).toBe(64); // minWidth

    store.setWidth('size', 999);
    expect(store.widthOf('size')).toBe(220); // maxWidth

    store.toggle('folders');

    // Re-create from persisted localStorage
    const restored = createColumnsStore();
    expect(restored.widthOf('size')).toBe(220);
    expect(restored.isVisible('folders')).toBe(false);
    expect(storage.has('luna.columns.v1')).toBe(true);

    restored.resetWidth('size');
    expect(restored.widthOf('size')).toBe(90);

    restored.reset();
    expect(restored.isVisible('folders')).toBe(true);
  });

  it('auto-hides optional columns gracefully on narrow pane widths while keeping user prefs intact', () => {
    const store = createColumnsStore();
    expect(store.computeLayout(1100).visibleKeys).toHaveLength(7);

    const medium = store.computeLayout(680);
    expect(medium.visibleKeys).not.toContain('allocated');
    expect(medium.visibleKeys).toContain('size');

    const narrow = store.computeLayout(420);
    expect(narrow.visibleKeys).toEqual(['name', 'size', 'percent']);
    expect(narrow.gridTemplate).toBe('minmax(130px, 1fr) 90px 48px');

    // Wide layout still reflects all enabled columns
    expect(store.computeLayout(1100).visibleKeys).toHaveLength(7);
  });
});
