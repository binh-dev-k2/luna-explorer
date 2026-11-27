import { afterEach, describe, expect, it, vi } from 'vitest';
import type { SizeSource } from '../api';
import { createSizeStore, type SizeTransport } from './sizes.svelte';

describe('createSizeStore debounce & source', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('coalesces rapid scheduleStart calls to the final path', async () => {
    vi.useFakeTimers();
    const started: string[] = [];
    const transport: SizeTransport = {
      async dirSize(path, requestId, onBatch) {
        started.push(path);
        onBatch({
          requestId,
          items: [],
          totalSize: 128,
          totalAllocated: 4096,
          totalFiles: 1,
          totalFolders: 0,
          done: true,
          source: 'mft',
        });
      },
      async cancelDirSize() {},
    };

    const store = createSizeStore(transport);
    store.scheduleStart('C:\\A', 120);
    store.scheduleStart('C:\\B', 120);
    store.scheduleStart('C:\\C', 120);

    await vi.advanceTimersByTimeAsync(119);
    expect(started).toEqual([]);

    await vi.advanceTimersByTimeAsync(1);
    expect(started).toEqual(['C:\\C']);
    expect(store.source).toBe('mft');
  });

  it('cancels pending scheduleStart on clear() and stop()', async () => {
    vi.useFakeTimers();
    const started: string[] = [];
    const transport: SizeTransport = {
      async dirSize(path) {
        started.push(path);
      },
      async cancelDirSize() {},
    };

    const store = createSizeStore(transport);
    store.scheduleStart('D:\\One', 120);
    store.clear();
    await vi.advanceTimersByTimeAsync(200);
    expect(started).toEqual([]);

    store.scheduleStart('D:\\Two', 120);
    await store.stop();
    await vi.advanceTimersByTimeAsync(200);
    expect(started).toEqual([]);
  });

  it('updates source across mft, cache, scan and resets on clear()', async () => {
    let nextSource: SizeSource = 'mft';
    const store = createSizeStore({
      async dirSize(_path, requestId, onBatch) {
        onBatch({
          requestId,
          items: [],
          totalSize: 64,
          totalAllocated: 4096,
          totalFiles: 1,
          totalFolders: 0,
          done: true,
          source: nextSource,
        });
      },
      async cancelDirSize() {},
    });

    for (const expected of ['mft', 'cache', 'scan'] as const) {
      nextSource = expected;
      await store.start(`C:\\${expected}`);
      expect(store.source).toBe(expected);
    }

    store.clear();
    expect(store.source).toBeNull();
  });

  it('settles clear() and stop() cleanly after start() without throwing', async () => {
    const cancelled: number[] = [];
    const store = createSizeStore({
      async dirSize() {
        return new Promise<void>(() => {});
      },
      async cancelDirSize(requestId) {
        cancelled.push(requestId);
      },
    });

    void store.start('C:\\Active');
    expect(store.scanning).toBe(true);
    store.clear();
    store.clear();
    expect(store.scanning).toBe(false);
    expect(cancelled).toEqual([1]);

    await store.stop();
    expect(store.scanning).toBe(false);
  });
});
