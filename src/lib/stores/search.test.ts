import { afterEach, describe, expect, it, vi } from 'vitest';
import type { SearchHit } from '../api';
import { createSearchStore, resolveSearchScope } from './search.svelte';

function makeHit(name: string, path: string): SearchHit {
  return {
    name,
    path,
    parentDir: 'C:\\Docs',
    isDir: false,
    size: 1024,
    modified: 1_780_000_000_000,
    ext: 'pdf',
    score: 120,
  };
}

describe('createSearchStore', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('resolves folder vs drive scope cleanly', () => {
    expect(resolveSearchScope('d:\\Work\\luna', 'folder')).toBe('d:\\Work\\luna');
    expect(resolveSearchScope('d:\\Work\\luna', 'drive')).toBe('D:\\');
    expect(resolveSearchScope('', 'drive')).toBeUndefined();
  });

  it('debounces queries by 50ms and drops stale responses', async () => {
    vi.useFakeTimers();
    let resolveFirst!: (hits: SearchHit[]) => void;
    let resolveSecond!: (hits: SearchHit[]) => void;
    const runner = vi
      .fn<(q: string, s?: string) => Promise<SearchHit[]>>()
      .mockImplementationOnce(() => new Promise((r) => { resolveFirst = r; }))
      .mockImplementationOnce(() => new Promise((r) => { resolveSecond = r; }));

    const store = createSearchStore(runner, 50);
    store.setQuery('rep', 'C:\\Docs');
    expect(runner).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(50);
    expect(runner).toHaveBeenCalledTimes(1);
    expect(runner).toHaveBeenLastCalledWith('rep', 'C:\\Docs');

    store.setQuery('report ext:pdf', 'C:\\Docs');
    await vi.advanceTimersByTimeAsync(50);
    expect(runner).toHaveBeenCalledTimes(2);

    resolveSecond([makeHit('report.pdf', 'C:\\Docs\\report.pdf')]);
    await Promise.resolve();
    resolveFirst([makeHit('stale.pdf', 'C:\\Docs\\stale.pdf')]);
    await Promise.resolve();

    expect(store.hits.map((h) => h.name)).toEqual(['report.pdf']);
    expect(store.loading).toBe(false);

    store.setQuery('   ', 'C:\\Docs');
    expect(store.hits).toEqual([]);
    store.dispose();
  });
});
