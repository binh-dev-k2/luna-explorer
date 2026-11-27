import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AppSettings } from '../api';
import { createSettingsStore } from './settings.svelte';

describe('createSettingsStore', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('loads persisted settings and debounces updates back to transport', async () => {
    vi.useFakeTimers();
    const save = vi.fn().mockResolvedValue(undefined);
    const initial: AppSettings = {
      showHidden: false,
      showExtensions: true,
      viewMode: 'grid96',
      previewOpen: true,
    };
    const store = createSettingsStore({
      load: async () => initial,
      save,
    });

    await store.load();
    expect(store.loaded).toBe(true);
    expect(store.showHidden).toBe(false);
    expect(store.viewMode).toBe('grid96');
    expect(store.previewOpen).toBe(true);

    store.cycleViewMode();
    expect(store.viewMode).toBe('grid192');
    store.toggleExtensions();
    store.togglePreview();
    expect(save).not.toHaveBeenCalled();

    vi.advanceTimersByTime(220);
    expect(save).toHaveBeenCalledTimes(1);
    expect(save).toHaveBeenCalledWith({
      showHidden: false,
      showExtensions: false,
      viewMode: 'grid192',
      previewOpen: false,
    });
    store.dispose();
  });
});
