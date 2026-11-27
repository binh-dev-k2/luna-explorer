import { describe, expect, it } from 'vitest';
import type { DirBatch, DirSizeItem, FileEntry } from '../api';
import { createExplorerStore, type DirTransport } from './tabs.svelte';

function file(name: string, size = 10): FileEntry {
  return { name, isDir: false, size, modified: 1000, created: 1000, attrs: 0, ext: 'txt' };
}

function folder(name: string): FileEntry {
  return { name, isDir: true, size: 0, modified: 1000, created: 1000, attrs: 16, ext: '' };
}

describe('createExplorerStore', () => {
  it('tracks navigation history across back, forward, and up', async () => {
    const map = new Map<string, FileEntry[]>([
      ['C:\\', [folder('Windows')]],
      ['C:\\Windows', [folder('System32'), file('win.ini')]],
      ['C:\\Windows\\System32', [file('cmd.exe')]],
    ]);

    const transport: DirTransport = {
      async listDir(path, requestId, onBatch) {
        onBatch({ requestId, entries: map.get(path) ?? [], done: true });
      },
      async cancelList() {},
    };

    const store = createExplorerStore(transport);
    await store.navigate('C:\\');
    expect(store.canGoBack).toBe(false);
    expect(store.canGoUp).toBe(false);

    await store.navigate('C:\\Windows');
    expect(store.canGoBack).toBe(true);
    expect(store.canGoUp).toBe(true);
    expect(store.entries.map((e) => e.name)).toEqual(['System32', 'win.ini']);

    await store.navigate('C:\\Windows\\System32');
    expect(store.path).toBe('C:\\Windows\\System32');

    await store.goBack();
    expect(store.path).toBe('C:\\Windows');
    expect(store.canGoForward).toBe(true);

    await store.goForward();
    expect(store.path).toBe('C:\\Windows\\System32');

    await store.goUp();
    expect(store.path).toBe('C:\\Windows');
  });

  it('cancels previous request and ignores stale batches', async () => {
    const cancelled: number[] = [];
    let emitBatch!: (batch: DirBatch) => void;
    let callCount = 0;

    const transport: DirTransport = {
      async listDir(_path, requestId, onBatch) {
        callCount += 1;
        if (callCount === 1) {
          emitBatch = onBatch;
          return new Promise<void>(() => {});
        }
        onBatch({ requestId, entries: [file('fresh.txt')], done: true });
      },
      async cancelList(requestId) {
        cancelled.push(requestId);
      },
    };

    const store = createExplorerStore(transport);
    void store.navigate('C:\\Slow');
    await store.navigate('C:\\Fast');

    expect(cancelled).toEqual([1]);
    emitBatch({ requestId: 1, entries: [file('stale.txt')], done: true });
    expect(store.entries.map((e) => e.name)).toEqual(['fresh.txt']);
    expect(store.status).toBe('ready');
  });

  it('streams multi-batch results and sorts final entries', async () => {
    const transport: DirTransport = {
      async listDir(_path, requestId, onBatch) {
        onBatch({ requestId, entries: [file('b.txt'), folder('Zeta')], done: false });
        onBatch({ requestId, entries: [file('a.txt'), folder('Alpha')], done: true });
      },
      async cancelList() {},
    };

    const store = createExplorerStore(transport);
    await store.navigate('D:\\Data');
    expect(store.status).toBe('ready');
    expect(store.loadedCount).toBe(4);
    expect(store.entries.map((e) => e.name)).toEqual(['Alpha', 'Zeta', 'a.txt', 'b.txt']);
  });

  it('captures friendly error messages and recovers on retry', async () => {
    let shouldFail = true;
    const transport: DirTransport = {
      async listDir(_path, requestId, onBatch) {
        if (shouldFail) {
          throw { code: 'ACCESS_DENIED', message: 'Không có quyền truy cập: C:\\Secret' };
        }
        onBatch({ requestId, entries: [file('ok.txt')], done: true });
      },
      async cancelList() {},
    };

    const store = createExplorerStore(transport);
    await store.navigate('C:\\Secret');
    expect(store.status).toBe('error');
    expect(store.error).toContain('Không có quyền truy cập');

    shouldFail = false;
    await store.refresh();
    expect(store.status).toBe('ready');
    expect(store.error).toBeNull();
    expect(store.entries.map((e) => e.name)).toEqual(['ok.txt']);
  });

  it('resorts folders using TreeSize sizeMap via setSort and resort', async () => {
    const transport: DirTransport = {
      async listDir(_path, requestId, onBatch) {
        onBatch({
          requestId,
          entries: [folder('Alpha'), folder('Beta'), file('z.txt', 50)],
          done: true,
        });
      },
      async cancelList() {},
    };

    const store = createExplorerStore(transport);
    await store.navigate('C:\\Projects');

    const sizeMap = new Map<string, DirSizeItem>([
      ['Alpha', { name: 'Alpha', size: 100, allocated: 4096, files: 1, folders: 0, scanning: false }],
      ['Beta', { name: 'Beta', size: 900, allocated: 4096, files: 3, folders: 1, scanning: false }],
    ]);

    store.setSort('size', sizeMap);
    expect(store.entries.map((e) => e.name)).toEqual(['Alpha', 'Beta', 'z.txt']);

    store.setSort('size');
    expect(store.entries.map((e) => e.name)).toEqual(['Beta', 'Alpha', 'z.txt']);

    sizeMap.set('Alpha', { name: 'Alpha', size: 2000, allocated: 8192, files: 5, folders: 2, scanning: false });
    store.resort(sizeMap);
    expect(store.entries.map((e) => e.name)).toEqual(['Alpha', 'Beta', 'z.txt']);
  });

  it('applies incremental watcher diffs while preserving sort order and ignoring stale paths', async () => {
    const transport: DirTransport = {
      async listDir(_path, requestId, onBatch) {
        onBatch({
          requestId,
          entries: [folder('Docs'), file('a.txt', 100), file('b.txt', 300)],
          done: true,
        });
      },
      async cancelList() {},
    };

    const store = createExplorerStore(transport);
    await store.navigate('D:\\Work');
    store.setSort('size');
    store.setSort('size'); // desc: Docs, b.txt (300), a.txt (100)

    expect(
      store.applyDiff({ path: 'C:\\Other', added: [file('x.txt', 999)], removed: [], modified: [] }),
    ).toBe(false);

    const applied = store.applyDiff({
      path: 'd:/work/',
      added: [file('huge.bin', 900)],
      removed: ['b.txt'],
      modified: [file('a.txt', 1200)],
    });
    expect(applied).toBe(true);
    expect(store.loadedCount).toBe(3);
    expect(store.entries.map((e) => e.name)).toEqual(['Docs', 'a.txt', 'huge.bin']);
  });

  it('performs double-buffered silent refresh without clearing entries and supports optimistic edits', async () => {
    let emitDone!: (b: { requestId: number; entries: ReturnType<typeof file>[]; done: boolean }) => void;
    let call = 0;
    const store = createExplorerStore({
      async listDir(_path, requestId, onBatch) {
        call += 1;
        if (call === 1) {
          onBatch({ requestId, entries: [folder('Sub'), file('old.txt', 100)], done: true });
          return;
        }
        onBatch({ requestId, entries: [folder('Sub')], done: false });
        await new Promise<void>((resolve) => {
          emitDone = (b) => {
            onBatch(b);
            resolve();
          };
        });
      },
      async cancelList() {},
    });

    await store.navigate('C:\\Demo');
    store.optimisticRename('old.txt', 'new.log');
    expect(store.entries.map((e) => `${e.name}:${e.ext}`)).toEqual(['Sub:', 'new.log:log']);
    store.optimisticAddFolder('Alpha');
    expect(store.entries.map((e) => e.name)).toEqual(['Alpha', 'Sub', 'new.log']);
    store.optimisticRemove(['Alpha']);
    expect(store.entries.map((e) => e.name)).toEqual(['Sub', 'new.log']);

    const refreshPromise = store.refresh({ silent: true });
    expect(store.status).toBe('ready');
    expect(store.refreshing).toBe(true);
    expect(store.entries.map((e) => e.name)).toEqual(['Sub', 'new.log']);

    emitDone({ requestId: 2, entries: [file('fresh.bin', 50)], done: true });
    await refreshPromise;
    expect(store.refreshing).toBe(false);
    expect(store.entries.map((e) => e.name)).toEqual(['Sub', 'fresh.bin']);
  });
});
