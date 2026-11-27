import { getThumbnail, type FileEntry } from '../api';
import { joinPath } from '../utils/format';

const MAX_CACHE_SIZE = 500;
const MAX_CONCURRENT = 4;

export interface ThumbTransport {
  (path: string, size: number, modified: number, fileSize: number): Promise<string | null>;
}

/** Builds deterministic cache key matching path, target thumbnail pixel size, modified timestamp, and byte size. */
export function thumbKey(path: string, size: number, modified: number, fileSize: number): string {
  return `${path.toLowerCase()}|${size}|${modified}|${fileSize}`;
}

/** Coordinates visible-only thumbnail fetching with bounded concurrency (4) and 500-entry LRU cache. */
export function createThumbnailStore(fetcher: ThumbTransport = getThumbnail) {
  let version = $state(0);
  const cache = new Map<string, string>();
  const negative = new Set<string>();
  const inflight = new Set<string>();
  const queue: Array<{ key: string; path: string; size: number; modified: number; fileSize: number }> = [];
  let activeCount = 0;
  let disposed = false;

  function insertCache(key: string, url: string) {
    if (cache.has(key)) cache.delete(key);
    cache.set(key, url);
    if (cache.size > MAX_CACHE_SIZE) {
      const oldest = cache.keys().next().value;
      if (oldest !== undefined) cache.delete(oldest);
    }
    version += 1;
  }

  function pump() {
    while (!disposed && activeCount < MAX_CONCURRENT && queue.length > 0) {
      const job = queue.shift()!;
      activeCount += 1;
      void fetcher(job.path, job.size, job.modified, job.fileSize)
        .then((url) => {
          if (disposed) return;
          if (url) insertCache(job.key, url);
          else {
            if (negative.size > MAX_CACHE_SIZE) negative.clear();
            negative.add(job.key);
          }
        })
        .catch(() => {})
        .finally(() => {
          activeCount -= 1;
          inflight.delete(job.key);
          pump();
        });
    }
  }

  return {
    get(path: string, size: number, modified: number, fileSize: number): string | undefined {
      void version;
      return cache.get(thumbKey(path, size, modified, fileSize));
    },
    requestVisible(dir: string, entries: readonly FileEntry[], size: number) {
      if (!dir || disposed) return;
      for (const entry of entries) {
        if (entry.isDir) continue;
        const full = joinPath(dir, entry.name);
        const key = thumbKey(full, size, entry.modified, entry.size);
        if (cache.has(key) || negative.has(key) || inflight.has(key)) continue;
        inflight.add(key);
        queue.push({ key, path: full, size, modified: entry.modified, fileSize: entry.size });
      }
      pump();
    },
    clear() {
      queue.length = 0;
      negative.clear();
      cache.clear();
      version += 1;
    },
    dispose() {
      disposed = true;
      queue.length = 0;
    },
  };
}

export type ThumbnailStore = ReturnType<typeof createThumbnailStore>;
