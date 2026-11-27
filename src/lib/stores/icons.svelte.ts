import { getIcons } from '../api';

export type IconFetcher = (keys: string[]) => Promise<Record<string, string>>;

export function createIconStore(fetcher: IconFetcher = getIcons) {
  const cache = new Map<string, string>();
  const pending = new Set<string>();
  const inFlight = new Set<string>();
  let revision = $state(0);
  let timer: ReturnType<typeof setTimeout> | null = null;

  async function flush(): Promise<void> {
    timer = null;
    if (pending.size === 0) {
      return;
    }
    const batch = [...pending];
    pending.clear();
    for (const key of batch) {
      inFlight.add(key);
    }
    try {
      const icons = await fetcher(batch);
      let updated = false;
      for (const [key, dataUrl] of Object.entries(icons)) {
        if (dataUrl) {
          cache.set(key, dataUrl);
          updated = true;
        }
      }
      if (updated) {
        revision += 1;
      }
    } catch {
      // Keep fallback placeholder if an individual icon batch fails.
    } finally {
      for (const key of batch) {
        inFlight.delete(key);
      }
    }
  }

  return {
    getIcon(key: string): string | undefined {
      void revision;
      return cache.get(key);
    },
    requestVisible(keys: readonly string[]): void {
      let added = false;
      for (const key of keys) {
        if (!key || cache.has(key) || inFlight.has(key) || pending.has(key)) {
          continue;
        }
        pending.add(key);
        added = true;
      }
      if (added && timer === null) {
        timer = setTimeout(() => {
          void flush();
        }, 16);
      }
    },
    dispose(): void {
      if (timer !== null) {
        clearTimeout(timer);
        timer = null;
      }
      pending.clear();
    },
  };
}

export type IconStore = ReturnType<typeof createIconStore>;
