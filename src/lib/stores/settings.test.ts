import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AppSettings } from '../api';
import { createSettingsStore, DEFAULT_EXPLORER_SNOOZE_MS } from './settings.svelte';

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
    expect(store.defaultExplorerPrompt).toBe('unasked');
    expect(store.defaultExplorerSnoozeUntil).toBe(0);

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
      defaultExplorerPrompt: 'unasked',
      defaultExplorerSnoozeUntil: 0,
    });
    store.dispose();
  });

  it('persists 7-day snooze and permanent dismiss choices for default-explorer prompt', async () => {
    vi.useFakeTimers();
    const save = vi.fn().mockResolvedValue(undefined);
    const store = createSettingsStore({
      load: async () => ({
        showHidden: true,
        showExtensions: true,
        viewMode: 'details',
        previewOpen: false,
      }),
      save,
    });

    await store.load();
    const now = 1_700_000_000_000;
    store.snoozeDefaultExplorerPrompt(now);
    expect(store.defaultExplorerPrompt).toBe('snoozed');
    expect(store.defaultExplorerSnoozeUntil).toBe(now + DEFAULT_EXPLORER_SNOOZE_MS);

    vi.advanceTimersByTime(220);
    expect(save).toHaveBeenLastCalledWith(
      expect.objectContaining({
        defaultExplorerPrompt: 'snoozed',
        defaultExplorerSnoozeUntil: now + DEFAULT_EXPLORER_SNOOZE_MS,
      }),
    );

    store.dismissDefaultExplorerPrompt();
    vi.advanceTimersByTime(220);
    expect(save).toHaveBeenLastCalledWith(
      expect.objectContaining({
        defaultExplorerPrompt: 'dismissed',
        defaultExplorerSnoozeUntil: 0,
      }),
    );
    store.dispose();
  });
});
