import { describe, expect, it } from 'vitest';
import type { DirSizeBatch, DirSizeItem } from '../api';
import { createSizeStore, type SizeTransport } from './sizes.svelte';

function sizeItem(name: string, size: number, allocated = size, files = 1, folders = 0): DirSizeItem {
  return { name, size, allocated, files, folders, scanning: false };
}

describe('createSizeStore', () => {
  it('accumulates streamed batches and computes percentOf', async () => {
    const transport: SizeTransport = {
      async dirSize(_path, requestId, onBatch) {
        onBatch({
          requestId,
          items: [sizeItem('Alpha', 300, 4096, 2, 1)],
          totalSize: 300,
          totalAllocated: 4096,
          totalFiles: 2,
          totalFolders: 1,
          done: false,
        });
        onBatch({
          requestId,
          items: [sizeItem('Beta', 600, 8192, 4, 2)],
          totalSize: 1000,
          totalAllocated: 12288,
          totalFiles: 7,
          totalFolders: 3,
          done: true,
        });
      },
      async cancelDirSize() {},
    };

    const store = createSizeStore(transport);
    expect(store.percentOf('Alpha', 0, true)).toBe(0);

    await store.start('C:\\Work');
    expect(store.scanning).toBe(false);
    expect(store.done).toBe(true);
    expect(store.totalSize).toBe(1000);
    expect(store.totalAllocated).toBe(12288);
    expect(store.totalFiles).toBe(7);
    expect(store.totalFolders).toBe(3);
    expect(store.get('Alpha')?.size).toBe(300);
    expect(store.snapshot().size).toBe(2);
    expect(store.percentOf('Alpha', 0, true)).toBeCloseTo(30);
    expect(store.percentOf('readme.txt', 100, false)).toBeCloseTo(10);
  });

  it('cancels previous request and rejects stale requestId batches', async () => {
    const cancelled: number[] = [];
    let emitStale!: (batch: DirSizeBatch) => void;
    let calls = 0;

    const transport: SizeTransport = {
      async dirSize(_path, requestId, onBatch) {
        calls += 1;
        if (calls === 1) {
          emitStale = onBatch;
          return new Promise<void>(() => {});
        }
        onBatch({
          requestId,
          items: [sizeItem('Fresh', 512)],
          totalSize: 512,
          totalAllocated: 4096,
          totalFiles: 1,
          totalFolders: 0,
          done: true,
        });
      },
      async cancelDirSize(requestId) {
        cancelled.push(requestId);
      },
    };

    const store = createSizeStore(transport);
    void store.start('C:\\Slow');
    await store.start('C:\\Fast');

    expect(cancelled).toEqual([1]);
    emitStale({
      requestId: 1,
      items: [sizeItem('Stale', 9999)],
      totalSize: 9999,
      totalAllocated: 9999,
      totalFiles: 99,
      totalFolders: 9,
      done: true,
    });

    expect(store.get('Stale')).toBeUndefined();
    expect(store.get('Fresh')?.size).toBe(512);
    expect(store.totalSize).toBe(512);
  });

  it('stops active scan, ignores late batches, and clears totals', async () => {
    const cancelled: number[] = [];
    let emitBatch!: (batch: DirSizeBatch) => void;

    const transport: SizeTransport = {
      async dirSize(_path, _requestId, onBatch) {
        emitBatch = onBatch;
        return new Promise<void>(() => {});
      },
      async cancelDirSize(requestId) {
        cancelled.push(requestId);
      },
    };

    const store = createSizeStore(transport);
    void store.start('D:\\Data');
    expect(store.scanning).toBe(true);

    emitBatch({
      requestId: 1,
      items: [sizeItem('Docs', 200)],
      totalSize: 200,
      totalAllocated: 4096,
      totalFiles: 1,
      totalFolders: 0,
      done: false,
    });

    await store.stop();
    expect(cancelled).toEqual([1]);
    expect(store.scanning).toBe(false);
    expect(store.done).toBe(false);

    emitBatch({
      requestId: 1,
      items: [sizeItem('Late', 500)],
      totalSize: 700,
      totalAllocated: 8192,
      totalFiles: 5,
      totalFolders: 1,
      done: true,
    });
    expect(store.get('Late')).toBeUndefined();
    expect(store.totalSize).toBe(200);

    store.clear();
    expect(store.totalSize).toBe(0);
    expect(store.snapshot().size).toBe(0);
  });

  it('preserves existing totals during same-path rescan and supports optimistic rename/remove', async () => {
    let emitDone!: (b: DirSizeBatch) => void;
    let call = 0;
    const store = createSizeStore({
      async dirSize(_path, requestId, onBatch) {
        call += 1;
        if (call === 1) {
          onBatch({
            requestId,
            items: [sizeItem('Alpha', 400), sizeItem('Beta', 600)],
            totalSize: 1000,
            totalAllocated: 8192,
            totalFiles: 2,
            totalFolders: 2,
            done: true,
          });
          return;
        }
        await new Promise<void>((resolve) => {
          emitDone = (b) => {
            onBatch(b);
            resolve();
          };
        });
      },
      async cancelDirSize() {},
    });

    await store.start('C:\\Work');
    store.renameEntry('Alpha', 'AlphaRenamed');
    expect(store.get('AlphaRenamed')?.size).toBe(400);
    expect(store.get('Alpha')).toBeUndefined();

    store.removeEntries(['Beta']);
    expect(store.get('Beta')).toBeUndefined();
    expect(store.totalSize).toBe(400);

    const rescan = store.start('C:\\Work', { preserve: true });
    expect(store.scanning).toBe(true);
    expect(store.get('AlphaRenamed')?.size).toBe(400);
    expect(store.totalSize).toBe(400);

    emitDone({
      requestId: 2,
      items: [sizeItem('AlphaRenamed', 450)],
      totalSize: 450,
      totalAllocated: 4096,
      totalFiles: 1,
      totalFolders: 1,
      done: true,
    });
    await rescan;
    expect(store.totalSize).toBe(450);
    expect(store.get('AlphaRenamed')?.size).toBe(450);
  });
});
