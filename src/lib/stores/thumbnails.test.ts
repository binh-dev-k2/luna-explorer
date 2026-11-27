import { describe, expect, it, vi } from 'vitest';
import type { FileEntry } from '../api';
import { createThumbnailStore } from './thumbnails.svelte';

function makeEntry(name: string, isDir = false): FileEntry {
  return { name, isDir, size: isDir ? 0 : 1024, modified: 100, created: 100, attrs: 0, ext: 'png' };
}

describe('createThumbnailStore', () => {
  it('caps concurrency at 4, skips directories, and caches resolved thumbnails', async () => {
    let running = 0;
    let peak = 0;
    const pending: Array<(val: string | null) => void> = [];
    const fetcher = vi.fn(async () => {
      running += 1;
      peak = Math.max(peak, running);
      return new Promise<string | null>((resolve) => {
        pending.push((v) => {
          running -= 1;
          resolve(v);
        });
      });
    });

    const store = createThumbnailStore(fetcher);
    const list = [
      makeEntry('Folder', true),
      ...Array.from({ length: 6 }, (_, i) => makeEntry(`img${i}.png`)),
    ];
    store.requestVisible('C:\\Pics', list, 96);

    expect(fetcher).toHaveBeenCalledTimes(4);
    expect(peak).toBe(4);

    while (pending.length > 0) {
      pending.shift()!('data:image/png;base64,abc');
      await Promise.resolve();
      await Promise.resolve();
    }

    expect(fetcher).toHaveBeenCalledTimes(6);
    expect(store.get('C:\\Pics\\img0.png', 96, 100, 1024)).toBe('data:image/png;base64,abc');
  });
});
