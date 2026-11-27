import { describe, expect, it } from 'vitest';
import { calcVirtualWindow, ROW_HEIGHT } from './virtual';

describe('calcVirtualWindow', () => {
  it('handles empty list safely', () => {
    expect(calcVirtualWindow(0, 0, 560)).toEqual({
      startIndex: 0,
      endIndex: 0,
      totalHeight: 0,
      offsetY: 0,
    });
  });

  it('renders only visible window plus overscan for 100k items', () => {
    const win = calcVirtualWindow(100_000, 28_000, 560, ROW_HEIGHT, 6);
    // row 1000..1020 visible (560 / 28 = 20 rows), overscan 6 => 994..1026
    expect(win.totalHeight).toBe(100_000 * 28);
    expect(win.startIndex).toBe(994);
    expect(win.endIndex).toBe(1026);
    expect(win.offsetY).toBe(994 * 28);
    expect(win.endIndex - win.startIndex).toBeLessThan(60);
  });

  it('clamps negative scrollTop and end of 200k list', () => {
    const top = calcVirtualWindow(200_000, -50, 500, ROW_HEIGHT, 4);
    expect(top.startIndex).toBe(0);
    expect(top.offsetY).toBe(0);

    const maxScroll = 200_000 * ROW_HEIGHT - 500;
    const bottom = calcVirtualWindow(200_000, maxScroll, 500, ROW_HEIGHT, 4);
    expect(bottom.endIndex).toBe(200_000);
    expect(bottom.startIndex).toBeGreaterThan(199_900);
  });

  it('calculates visible grid rows, columns, and clamped indices', async () => {
    const { calcGridWindow } = await import('./virtual');
    expect(calcGridWindow(0, 0, 500, 800, 140, 160).totalHeight).toBe(0);
    const grid = calcGridWindow(1000, 1600, 480, 600, 150, 160, 1);
    expect(grid.cols).toBe(4);
    expect(grid.rowCount).toBe(250);
    expect(grid.startRow).toBe(9);
    expect(grid.endRow).toBe(14);
    expect(grid.startIndex).toBe(36);
    expect(grid.endIndex).toBe(56);
    expect(grid.offsetY).toBe(9 * 160);
    expect(grid.totalHeight).toBe(250 * 160);
  });
});
