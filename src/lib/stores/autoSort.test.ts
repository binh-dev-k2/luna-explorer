import { afterEach, describe, expect, it, vi } from 'vitest';
import type { DirSizeItem, FileEntry } from '../api';
import { createAutoResort } from './autoSort';
import { createExplorerStore, type DirTransport } from './tabs.svelte';

function dirItem(name: string, size: number): DirSizeItem {
  return { name, size, allocated: size, files: 1, folders: 0, scanning: false };
}

function folder(name: string): FileEntry {
  return { name, isDir: true, size: 0, modified: 1000, created: 1000, attrs: 16, ext: '' };
}

function file(name: string, size: number): FileEntry {
  return { name, isDir: false, size, modified: 1000, created: 1000, attrs: 0, ext: 'bin' };
}

describe('createAutoResort', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('resorts immediately on done even across consecutive done navigations', () => {
    const resorts: Array<ReadonlyMap<string, DirSizeItem>> = [];
    const autoSort = createAutoResort(200);
    const snap1 = new Map<string, DirSizeItem>([['Alpha', dirItem('Alpha', 100)]]);
    const snap2 = new Map<string, DirSizeItem>([['Beta', dirItem('Beta', 500)]]);

    autoSort.sync({
      revision: 1, done: true, scanning: false, status: 'ready', sortKey: 'size',
      renaming: false, hasSelection: false, canLiveResort: () => true,
      getSnapshot: () => snap1, onResort: (s) => resorts.push(s),
    });
    autoSort.sync({
      revision: 2, done: true, scanning: false, status: 'ready', sortKey: 'size',
      renaming: false, hasSelection: false, canLiveResort: () => true,
      getSnapshot: () => snap2, onResort: (s) => resorts.push(s),
    });

    expect(resorts).toEqual([snap1, snap2]);
  });

  it('throttles live resorts during streaming and cancels pending timer when done', () => {
    vi.useFakeTimers();
    const calls: string[] = [];
    const autoSort = createAutoResort(200);
    let snap = new Map<string, DirSizeItem>([['A', dirItem('A', 200)]]);

    const base = {
      status: 'ready', sortKey: 'size' as const, renaming: false, hasSelection: false,
      canLiveResort: () => true, getSnapshot: () => snap,
      onResort: (s: ReadonlyMap<string, DirSizeItem>) => calls.push(`${s.size}:${s.get('B')?.size ?? 0}`),
    };

    autoSort.sync({ ...base, revision: 1, done: false, scanning: true });
    expect(calls).toEqual([]);

    snap = new Map([['A', dirItem('A', 200)], ['B', dirItem('B', 900)]]);
    autoSort.sync({ ...base, revision: 2, done: false, scanning: true });
    vi.advanceTimersByTime(199);
    expect(calls).toEqual([]);

    vi.advanceTimersByTime(1);
    expect(calls).toEqual(['2:900']);

    snap = new Map([['A', dirItem('A', 200)], ['B', dirItem('B', 1500)]]);
    autoSort.sync({ ...base, revision: 3, done: false, scanning: true });
    autoSort.sync({ ...base, revision: 4, done: true, scanning: false });
    expect(calls).toEqual(['2:900', '2:1500']);

    vi.advanceTimersByTime(500);
    expect(calls).toEqual(['2:900', '2:1500']);
  });

  it('resorts immediately on manual stop when partial sizes exist', () => {
    const resorted: number[] = [];
    const autoSort = createAutoResort(200);
    const snap = new Map<string, DirSizeItem>([['Docs', dirItem('Docs', 4096)]]);

    autoSort.sync({
      revision: 3, done: false, scanning: false, status: 'ready', sortKey: 'size',
      renaming: false, hasSelection: false, canLiveResort: () => true,
      getSnapshot: () => snap, onResort: (s) => resorted.push(s.size),
    });

    expect(resorted).toEqual([1]);
  });

  it('skips live mid-scan resort while renaming or selecting and cancels on name sort or cancel()', () => {
    vi.useFakeTimers();
    let count = 0;
    const autoSort = createAutoResort(200);
    const snap = new Map<string, DirSizeItem>([['Docs', dirItem('Docs', 100)]]);

    autoSort.sync({
      revision: 1, done: false, scanning: true, status: 'ready', sortKey: 'size',
      renaming: true, hasSelection: false, canLiveResort: () => false,
      getSnapshot: () => snap, onResort: () => { count += 1; },
    });
    autoSort.sync({
      revision: 2, done: false, scanning: true, status: 'ready', sortKey: 'size',
      renaming: false, hasSelection: true, canLiveResort: () => false,
      getSnapshot: () => snap, onResort: () => { count += 1; },
    });
    vi.advanceTimersByTime(300);
    expect(count).toBe(0);

    autoSort.sync({
      revision: 3, done: false, scanning: true, status: 'ready', sortKey: 'size',
      renaming: false, hasSelection: false, canLiveResort: () => true,
      getSnapshot: () => snap, onResort: () => { count += 1; },
    });
    autoSort.sync({
      revision: 3, done: false, scanning: true, status: 'ready', sortKey: 'name',
      renaming: false, hasSelection: false, canLiveResort: () => false,
      getSnapshot: () => snap, onResort: () => { count += 1; },
    });
    vi.advanceTimersByTime(300);
    expect(count).toBe(0);
  });

  it('re-sorts Folder B descending by size during live scan and completion after sorting Folder A', async () => {
    vi.useFakeTimers();
    const fsMap = new Map<string, FileEntry[]>([
      ['C:\\A', [folder('One'), folder('Two')]],
      ['C:\\A\\B', [folder('Alpha'), folder('Big'), folder('Small'), file('huge.iso', 500), file('tiny.txt', 10)]],
    ]);
    const transport: DirTransport = {
      async listDir(p, requestId, onBatch) {
        onBatch({ requestId, entries: fsMap.get(p) ?? [], done: true });
      },
      async cancelList() {},
    };

    const explorer = createExplorerStore(transport);
    const autoSort = createAutoResort(200);
    await explorer.navigate('C:\\A');

    // Click size twice in Folder A -> size descending
    explorer.setSort('size');
    explorer.setSort('size');
    expect(explorer.sortKey).toBe('size');
    expect(explorer.sortDir).toBe('desc');

    // Navigate into C:\A\B while keeping size desc sort
    await explorer.navigate('C:\\A\\B');
    const bSizes = new Map<string, DirSizeItem>();

    bSizes.set('Alpha', dirItem('Alpha', 1_000));
    bSizes.set('Small', dirItem('Small', 50));
    bSizes.set('Big', dirItem('Big', 90_000));

    autoSort.sync({
      revision: 1, done: false, scanning: true, status: explorer.status, sortKey: explorer.sortKey,
      renaming: false, hasSelection: false,
      canLiveResort: () => explorer.status === 'ready',
      getSnapshot: () => bSizes,
      onResort: (s) => explorer.resort(s),
    });

    vi.advanceTimersByTime(200);
    expect(explorer.entries.map((e) => e.name)).toEqual(['Big', 'Alpha', 'Small', 'huge.iso', 'tiny.txt']);

    bSizes.set('Small', dirItem('Small', 500_000));
    autoSort.sync({
      revision: 2, done: true, scanning: false, status: explorer.status, sortKey: explorer.sortKey,
      renaming: false, hasSelection: false,
      canLiveResort: () => explorer.status === 'ready',
      getSnapshot: () => bSizes,
      onResort: (s) => explorer.resort(s),
    });
    expect(explorer.entries.map((e) => e.name)).toEqual(['Small', 'Big', 'Alpha', 'huge.iso', 'tiny.txt']);
  });
});
