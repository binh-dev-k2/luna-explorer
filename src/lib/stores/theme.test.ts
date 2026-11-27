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

  it('reads persisted theme and syncs documentElement.dataset.theme', () => {
    const storage = new Map<string, string>([['luna.theme', 'light']]);
    const docEl: { dataset: Record<string, string> } = { dataset: {} };
    vi.stubGlobal('window', {});
    vi.stubGlobal('localStorage', {
      getItem: (k: string) => storage.get(k) ?? null,
      setItem: (k: string, v: string) => {
        storage.set(k, v);
      },
    });
    vi.stubGlobal('document', { documentElement: docEl });

    const store = createThemeStore();
    expect(store.mode).toBe('light');
    expect(docEl.dataset.theme).toBe('light');

    store.toggle();
    expect(store.mode).toBe('dark');
    expect(storage.get('luna.theme')).toBe('dark');
    expect(docEl.dataset.theme).toBe('dark');
  });
});
