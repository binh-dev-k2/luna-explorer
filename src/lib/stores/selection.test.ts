import { describe, expect, it } from 'vitest';
import { createSelectionStore } from './selection.svelte';

describe('createSelectionStore', () => {
  it('supports click, ctrl+click, shift+click, and selectAll', () => {
    const sel = createSelectionStore();
    sel.click(2, {}, 10);
    expect(sel.selectedIndices).toEqual([2]);
    expect(sel.focusedIndex).toBe(2);

    sel.click(5, { ctrl: true }, 10);
    expect(sel.selectedIndices).toEqual([2, 5]);

    sel.click(5, { ctrl: true }, 10);
    expect(sel.selectedIndices).toEqual([2]);

    sel.click(4, { shift: true }, 10);
    expect(sel.selectedIndices).toEqual([2, 3, 4]);

    sel.selectAll(4);
    expect(sel.selectedIndices).toEqual([0, 1, 2, 3]);
  });

  it('navigates with arrows, home/end, and shift range extension', () => {
    const sel = createSelectionStore();
    sel.click(1, {}, 6);
    expect(sel.moveFocus(1, 6, false)).toBe(2);
    expect(sel.selectedIndices).toEqual([2]);

    expect(sel.moveFocus(2, 6, true)).toBe(4);
    expect(sel.selectedIndices).toEqual([2, 3, 4]);

    expect(sel.moveTo(0, 6, true)).toBe(0);
    expect(sel.selectedIndices).toEqual([0, 1, 2]);

    expect(sel.moveTo(5, 6, false)).toBe(5);
    expect(sel.selectedIndices).toEqual([5]);
  });

  it('jumps by typed prefix with timeout reset and wrap-around', () => {
    const entries = [
      { name: 'Alpha' },
      { name: 'Beta' },
      { name: 'Báo cáo.pdf' },
      { name: 'Gamma' },
    ];
    const sel = createSelectionStore();

    expect(sel.typeahead('b', entries, 1000)).toBe(1);
    expect(sel.typeahead('á', entries, 1200)).toBe(2);
    expect(sel.typeahead('g', entries, 2500)).toBe(3);
    expect(sel.typeahead('a', entries, 3300)).toBe(0);
  });

  it('tracks selected names, re-selects by names case-insensitively, and focuses nearest neighbor', () => {
    const entries = [{ name: 'Alpha' }, { name: 'Beta.txt' }, { name: 'Gamma.log' }];
    const sel = createSelectionStore();

    sel.click(1, {}, 3);
    expect(sel.selectedNames(entries)).toEqual(['Beta.txt']);

    expect(sel.selectByNames(['gamma.log', 'alpha'], entries)).toBe(0);
    expect(sel.selectedIndices).toEqual([0, 2]);
    expect(sel.focusedIndex).toBe(0);
    expect(sel.selectByNames(['missing'], entries)).toBe(-1);

    expect(sel.focusNearest(5, 2)).toBe(1);
    expect(sel.selectedIndices).toEqual([1]);
    expect(sel.focusNearest(0, 0)).toBe(-1);
    expect(sel.count).toBe(0);
  });
});
