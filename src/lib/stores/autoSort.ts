import type { DirSizeItem, SortKey } from '../api';

export const SIZE_SORT_KEYS: ReadonlySet<SortKey> = new Set([
  'size',
  'allocated',
  'files',
  'folders',
  'percent',
]);

export interface AutoResortInput {
  revision: number;
  done: boolean;
  scanning: boolean;
  status: string;
  sortKey: SortKey;
  renaming: boolean;
  hasSelection: boolean;
  canLiveResort: () => boolean;
  getSnapshot: () => ReadonlyMap<string, DirSizeItem>;
  onResort: (snapshot: ReadonlyMap<string, DirSizeItem>) => void;
}

/** Coordinates immediate final/cached resorts and throttled live resorts during size scans. */
export function createAutoResort(throttleMs = 200) {
  let timer: ReturnType<typeof setTimeout> | null = null;

  function cancel(): void {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  }

  function sync(input: AutoResortInput): void {
    if (input.revision === 0 || input.status !== 'ready' || !SIZE_SORT_KEYS.has(input.sortKey)) {
      cancel();
      return;
    }
    const snap = input.getSnapshot();
    if (snap.size === 0 || input.renaming) {
      return;
    }
    if (input.done || !input.scanning) {
      cancel();
      input.onResort(snap);
      return;
    }
    if (!input.hasSelection && timer === null) {
      timer = setTimeout(() => {
        timer = null;
        if (!input.canLiveResort()) {
          return;
        }
        const latest = input.getSnapshot();
        if (latest.size > 0) {
          input.onResort(latest);
        }
      }, throttleMs);
    }
  }

  return { sync, cancel };
}
