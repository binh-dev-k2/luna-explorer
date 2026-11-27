import { afterEach, describe, expect, it, vi } from 'vitest';
import { iconKeyForEntry } from '../api';
import { createIconStore } from './icons.svelte';

describe('iconKeyForEntry', () => {
  it('uses shared dir key, extension key, and per-path key for exe/lnk/ico', () => {
    expect(iconKeyForEntry('C:\\', { name: 'Windows', isDir: true, ext: '' })).toBe('__dir__');
    expect(iconKeyForEntry('C:\\', { name: 'notes.txt', isDir: false, ext: 'txt' })).toBe(
      'ext:txt',
    );
    expect(iconKeyForEntry('C:\\Tools', { name: 'app.exe', isDir: false, ext: 'exe' })).toBe(
      'path:C:\\Tools\\app.exe',
    );
    expect(iconKeyForEntry('C:\\', { name: 'shortcut.lnk', isDir: false, ext: 'lnk' })).toBe(
      'path:C:\\shortcut.lnk',
    );
  });
});

describe('createIconStore', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('batches visible icon requests over 16ms and deduplicates cache hits', async () => {
    vi.useFakeTimers();
    const calls: string[][] = [];
    const store = createIconStore(async (keys) => {
      calls.push(keys);
      return Object.fromEntries(keys.map((k) => [k, `data:image/png;base64,${k}`]));
    });

    store.requestVisible(['__dir__', 'ext:txt', '__dir__']);
    store.requestVisible(['ext:md']);
    expect(calls).toHaveLength(0);

    await vi.advanceTimersByTimeAsync(16);
    expect(calls).toHaveLength(1);
    expect(calls[0]).toEqual(['__dir__', 'ext:txt', 'ext:md']);
    expect(store.getIcon('ext:txt')).toBe('data:image/png;base64,ext:txt');

    store.requestVisible(['ext:txt', '__dir__']);
    await vi.advanceTimersByTimeAsync(20);
    expect(calls).toHaveLength(1);
    store.dispose();
  });
});
