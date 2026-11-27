import { afterEach, describe, expect, it, vi } from 'vitest';
import { createThemeStore } from './theme.svelte';

describe('createThemeStore', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('defaults to dark mode in non-browser environment and toggles safely', () => {
    const store = createThemeStore();
    expect(store.mode).toBe('dark');
    store.toggle();
    expect(store.mode).toBe('light');
    store.setMode('dark');
    expect(store.mode).toBe('dark');
  });

  it('reads persisted theme and syncs dataset, root backgroundColor, and color-scheme meta', () => {
    const storage = new Map<string, string>([['luna.theme', 'light']]);
    const docEl: { dataset: Record<string, string>; style: { backgroundColor: string } } = {
      dataset: {},
      style: { backgroundColor: '' },
    };
    let metaContent = 'dark';
    const metaEl = { setAttribute: (_name: string, value: string) => { metaContent = value; } };
    vi.stubGlobal('window', {});
    vi.stubGlobal('localStorage', {
      getItem: (k: string) => storage.get(k) ?? null,
      setItem: (k: string, v: string) => {
        storage.set(k, v);
      },
    });
    vi.stubGlobal('document', {
      documentElement: docEl,
      querySelector: (selector: string) => (selector === 'meta[name="color-scheme"]' ? metaEl : null),
    });

    const store = createThemeStore();
    expect(store.mode).toBe('light');
    expect(docEl.dataset.theme).toBe('light');
    expect(docEl.style.backgroundColor).toBe('#ffffff');
    expect(metaContent).toBe('light');

    store.toggle();
    expect(store.mode).toBe('dark');
    expect(storage.get('luna.theme')).toBe('dark');
    expect(docEl.dataset.theme).toBe('dark');
    expect(docEl.style.backgroundColor).toBe('#0a0a0a');
    expect(metaContent).toBe('dark');
  });
});
