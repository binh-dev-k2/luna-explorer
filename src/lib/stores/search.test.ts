import { afterEach, describe, expect, it, vi } from 'vitest';
import type { SearchHit, SearchResponse } from '../api';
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

function makeResp(hits: SearchHit[], adminRequired = false, searchedScope: string | null = null): SearchResponse {
  return { hits, adminRequired, searchedScope };
}

describe('createSearchStore', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('resolves folder, drive, and all-NTFS scopes cleanly', () => {
    expect(resolveSearchScope('d:\\Work\\luna', 'folder')).toBe('d:\\Work\\luna');
    expect(resolveSearchScope('d:\\Work\\luna', 'drive')).toBe('D:\\');
    expect(resolveSearchScope('d:\\Work\\luna', 'all')).toBeUndefined();
    expect(resolveSearchScope('', 'drive')).toBeUndefined();
  });

  it('debounces queries by 50ms, drops stale responses, and surfaces admin notice', async () => {
    vi.useFakeTimers();
    let resolveFirst!: (res: SearchResponse) => void;
    let resolveSecond!: (res: SearchResponse) => void;
    const runner = vi
      .fn<(q: string, s?: string, fb?: string) => Promise<SearchResponse>>()
      .mockImplementationOnce(() => new Promise((r) => { resolveFirst = r; }))
      .mockImplementationOnce(() => new Promise((r) => { resolveSecond = r; }));

    const store = createSearchStore(runner, 50);
    store.setQuery('rep', 'C:\\Docs');
    expect(runner).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(50);
    expect(runner).toHaveBeenCalledTimes(1);
    expect(runner).toHaveBeenLastCalledWith('rep', 'C:\\Docs', 'C:\\Docs');

    store.setScopeMode('all', 'C:\\Docs');
    expect(runner).toHaveBeenCalledTimes(2);
    expect(runner).toHaveBeenLastCalledWith('rep', undefined, 'C:\\Docs');

    resolveSecond(makeResp([makeHit('report.pdf', 'C:\\Docs\\report.pdf')], true, 'C:\\Docs'));
    await Promise.resolve();
    resolveFirst(makeResp([makeHit('stale.pdf', 'C:\\Docs\\stale.pdf')], false, 'C:\\Docs'));
    await Promise.resolve();

    expect(store.hits.map((h) => h.name)).toEqual(['report.pdf']);
    expect(store.adminRequired).toBe(true);
    expect(store.searchedScope).toBe('C:\\Docs');
    expect(store.loading).toBe(false);

    store.setQuery('   ', 'C:\\Docs');
    expect(store.hits).toEqual([]);
    expect(store.adminRequired).toBe(false);
    store.dispose();
  });
});
