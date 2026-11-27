import type { FileEntry } from '../api';

function makeRangeSet(a: number, b: number, maxExclusive: number): Set<number> {
  const lo = Math.max(0, Math.min(a, b));
  const hi = Math.min(maxExclusive - 1, Math.max(a, b));
  const next = new Set<number>();
  for (let i = lo; i <= hi; i += 1) {
    next.add(i);
  }
  return next;
}

export function createSelectionStore() {
  let selected = $state.raw<Set<number>>(new Set());
  let focusedIndex = $state(-1);
  let anchorIndex = $state(-1);
  let typeQuery = '';
  let lastTypeAt = 0;

  const count = $derived(selected.size);
  const selectedIndices = $derived([...selected].sort((a, b) => a - b));

  function setSingle(index: number): void {
    selected = new Set([index]);
    focusedIndex = index;
    anchorIndex = index;
  }

  return {
    get focusedIndex() {
      return focusedIndex;
    },
    get count() {
      return count;
    },
    get selectedIndices() {
      return selectedIndices;
    },
    isSelected(index: number): boolean {
      return selected.has(index);
    },
    clear(): void {
      selected = new Set();
      focusedIndex = -1;
      anchorIndex = -1;
      typeQuery = '';
    },
    selectedNames(entries: readonly Pick<FileEntry, 'name'>[]): string[] {
      return selectedIndices.map((i) => entries[i]?.name).filter((n): n is string => Boolean(n));
    },
    selectByNames(names: readonly string[], entries: readonly Pick<FileEntry, 'name'>[]): number {
      if (names.length === 0 || entries.length === 0) return -1;
      const want = new Set(names.map((n) => n.toLowerCase()));
      const matches: number[] = [];
      for (let i = 0; i < entries.length; i += 1) {
        if (want.has(entries[i].name.toLowerCase())) matches.push(i);
      }
      if (matches.length === 0) return -1;
      selected = new Set(matches);
      focusedIndex = matches[0];
      anchorIndex = matches[0];
      return matches[0];
    },
    focusNearest(index: number, totalCount: number): number {
      if (totalCount <= 0) {
        selected = new Set();
        focusedIndex = -1;
        anchorIndex = -1;
        return -1;
      }
      const next = Math.max(0, Math.min(totalCount - 1, index));
      setSingle(next);
      return next;
    },
    click(index: number, opts: { ctrl?: boolean; shift?: boolean }, totalCount: number): void {
      if (index < 0 || index >= totalCount) {
        return;
      }
      if (opts.shift && anchorIndex >= 0 && anchorIndex < totalCount) {
        selected = makeRangeSet(anchorIndex, index, totalCount);
        focusedIndex = index;
        return;
      }
      if (opts.ctrl) {
        const next = new Set(selected);
        if (next.has(index)) {
          next.delete(index);
          if (anchorIndex === index) {
            let fallback = -1;
            for (const item of next) {
              fallback = item;
            }
            anchorIndex = fallback;
          }
        } else {
          next.add(index);
          anchorIndex = index;
        }
        selected = next;
        focusedIndex = index;
        return;
      }
      setSingle(index);
    },
    selectAll(totalCount: number): void {
      if (totalCount <= 0) {
        return;
      }
      selected = makeRangeSet(0, totalCount - 1, totalCount);
      if (focusedIndex < 0 || focusedIndex >= totalCount) {
        focusedIndex = 0;
        anchorIndex = 0;
      }
    },
    selectRange(
      start: number,
      end: number,
      totalCount: number,
      additive: boolean,
      baseSet?: ReadonlySet<number>,
    ): void {
      if (totalCount <= 0) {
        return;
      }
      const range = makeRangeSet(start, end, totalCount);
      if (additive && baseSet) {
        const merged = new Set(baseSet);
        for (const idx of range) {
          merged.add(idx);
        }
        selected = merged;
      } else {
        selected = range;
      }
      const clampedEnd = Math.max(0, Math.min(totalCount - 1, end));
      focusedIndex = clampedEnd;
      anchorIndex = Math.max(0, Math.min(totalCount - 1, start));
    },
    snapshot(): Set<number> {
      return new Set(selected);
    },
    moveTo(target: number, totalCount: number, extendShift: boolean): number {
      if (totalCount <= 0) {
        return -1;
      }
      const next = Math.max(0, Math.min(totalCount - 1, target));
      if (extendShift) {
        const anchor = anchorIndex >= 0 && anchorIndex < totalCount ? anchorIndex : next;
        selected = makeRangeSet(anchor, next, totalCount);
        anchorIndex = anchor;
        focusedIndex = next;
      } else {
        setSingle(next);
      }
      return next;
    },
    moveFocus(delta: number, totalCount: number, extendShift: boolean): number {
      if (totalCount <= 0) {
        return -1;
      }
      const base = focusedIndex < 0 ? 0 : focusedIndex;
      return this.moveTo(base + delta, totalCount, extendShift);
    },
    typeahead(char: string, entries: readonly Pick<FileEntry, 'name'>[], now = Date.now()): number {
      if (entries.length === 0 || !char) {
        return -1;
      }
      if (now - lastTypeAt > 700) {
        typeQuery = '';
      }
      lastTypeAt = now;
      const lowerChar = char.toLowerCase();
      typeQuery += lowerChar;

      const start = (focusedIndex >= 0 ? focusedIndex : -1) + 1;
      for (let offset = 0; offset < entries.length; offset += 1) {
        const idx = (start + offset) % entries.length;
        if (entries[idx].name.toLowerCase().startsWith(typeQuery)) {
          setSingle(idx);
          return idx;
        }
      }
      if (typeQuery.length > 1) {
        typeQuery = lowerChar;
        for (let offset = 0; offset < entries.length; offset += 1) {
          const idx = (start + offset) % entries.length;
          if (entries[idx].name.toLowerCase().startsWith(typeQuery)) {
            setSingle(idx);
            return idx;
          }
        }
      }
      return -1;
    },
  };
}

export type SelectionStore = ReturnType<typeof createSelectionStore>;
