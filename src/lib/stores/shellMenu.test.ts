import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ShellMenuResponse } from '../api';

vi.mock('../api', () => ({
  queryShellMenu: vi.fn(),
  invokeShellMenuItem: vi.fn(),
  closeShellMenu: vi.fn().mockResolvedValue(undefined),
}));

import { closeShellMenu, invokeShellMenuItem, queryShellMenu } from '../api';
import { createShellMenuStore } from './shellMenu.svelte';

function flushMicrotasks() {
  return Promise.resolve().then(() => Promise.resolve());
}

describe('createShellMenuStore', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('loads shell items asynchronously and sets loading flags', async () => {
    let resolveQuery!: (r: ShellMenuResponse) => void;
    vi.mocked(queryShellMenu).mockReturnValue(
      new Promise((res) => {
        resolveQuery = res;
      }),
    );

    const store = createShellMenuStore({
      runOp: (t) => t(),
      refresh: vi.fn().mockResolvedValue(undefined),
    });

    store.load('C:\\Work', ['a.zip']);
    expect(store.loading).toBe(true);
    expect(store.items).toEqual([]);

    resolveQuery({
      sessionId: 7,
      items: [
        { id: 100, label: 'Extract Here', icon: null, disabled: false, separator: false, children: [] },
      ],
    });
    await flushMicrotasks();

    expect(store.loading).toBe(false);
    expect(store.items).toHaveLength(1);
    expect(store.items[0].label).toBe('Extract Here');
  });

  it('closes stale response and discards items when closed or reopened mid-flight', async () => {
    let resolveFirst!: (r: ShellMenuResponse) => void;
    vi.mocked(queryShellMenu).mockReturnValueOnce(
      new Promise((res) => {
        resolveFirst = res;
      }),
    );

    const store = createShellMenuStore({
      runOp: (t) => t(),
      refresh: vi.fn().mockResolvedValue(undefined),
    });

    store.load('C:\\Work', []);
    store.close();
    expect(store.loading).toBe(false);

    resolveFirst({
      sessionId: 42,
      items: [{ id: 101, label: 'Stale', icon: null, disabled: false, separator: false, children: [] }],
    });
    await flushMicrotasks();

    expect(closeShellMenu).toHaveBeenCalledWith(42);
    expect(store.items).toEqual([]);
  });

  it('invokes active session item, refreshes explorer, and releases active session on close', async () => {
    vi.mocked(queryShellMenu).mockResolvedValue({
      sessionId: 9,
      items: [{ id: 105, label: 'WinRAR', icon: null, disabled: false, separator: false, children: [] }],
    });
    vi.mocked(invokeShellMenuItem).mockResolvedValue(undefined);
    const refresh = vi.fn().mockResolvedValue(undefined);
    const store = createShellMenuStore({ runOp: (t) => t(), refresh });

    store.load('C:\\Work', ['a.zip']);
    await flushMicrotasks();

    store.invoke(105);
    await flushMicrotasks();
    expect(invokeShellMenuItem).toHaveBeenCalledWith(9, 105);
    expect(refresh).toHaveBeenCalledTimes(1);
    expect(store.items).toEqual([]);

    store.load('C:\\Work', []);
    await flushMicrotasks();
    store.close();
    expect(closeShellMenu).toHaveBeenCalledWith(9);
  });

  it('deduplicates repeated ensureLoaded calls for the same open target and surfaces errors', async () => {
    vi.mocked(queryShellMenu).mockResolvedValueOnce({
      sessionId: 12,
      items: [{ id: 108, label: 'Git Bash Here', icon: null, disabled: false, separator: false, children: [] }],
    });
    const store = createShellMenuStore({
      runOp: (t) => t(),
      refresh: vi.fn().mockResolvedValue(undefined),
    });

    store.ensureLoaded('C:\\Work', ['a.txt']);
    store.ensureLoaded('C:\\Work', ['a.txt']);
    expect(queryShellMenu).toHaveBeenCalledTimes(1);
    await flushMicrotasks();

    store.ensureLoaded('C:\\Work', ['a.txt']);
    expect(queryShellMenu).toHaveBeenCalledTimes(1);
    expect(store.error).toBe(false);

    store.close();
    vi.mocked(queryShellMenu).mockRejectedValueOnce(new Error('COM failed'));
    store.ensureLoaded('C:\\Work', ['a.txt']);
    await flushMicrotasks();
    expect(queryShellMenu).toHaveBeenCalledTimes(2);
    expect(store.loading).toBe(false);
    expect(store.error).toBe(true);
  });
});
