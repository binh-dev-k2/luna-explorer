export const ROW_HEIGHT = 28;

export interface VirtualWindow {
  startIndex: number;
  endIndex: number;
  totalHeight: number;
  offsetY: number;
}

export function calcVirtualWindow(
  totalCount: number,
  scrollTop: number,
  viewportHeight: number,
  rowHeight: number = ROW_HEIGHT,
  overscan: number = 8,
): VirtualWindow {
  if (totalCount <= 0 || rowHeight <= 0) {
    return {
      startIndex: 0,
      endIndex: 0,
      totalHeight: 0,
      offsetY: 0,
    };
  }
  const safeScroll = Math.max(0, scrollTop);
  const safeViewport = Math.max(rowHeight, viewportHeight);
  const firstVisible = Math.floor(safeScroll / rowHeight);
  const visibleCount = Math.ceil(safeViewport / rowHeight);
  const startIndex = Math.max(0, firstVisible - overscan);
  const endIndex = Math.min(totalCount, firstVisible + visibleCount + overscan);

  return {
    startIndex,
    endIndex,
    totalHeight: totalCount * rowHeight,
    offsetY: startIndex * rowHeight,
  };
}

export interface GridWindow {
  cols: number;
  rowCount: number;
  startRow: number;
  endRow: number;
  startIndex: number;
  endIndex: number;
  totalHeight: number;
  offsetY: number;
}

/** Computes visible cell range and vertical offset for a fixed-size virtualized thumbnail grid. */
export function calcGridWindow(
  totalCount: number,
  scrollTop: number,
  viewportHeight: number,
  viewportWidth: number,
  cellWidth: number,
  cellHeight: number,
  overscan: number = 2,
): GridWindow {
  if (totalCount <= 0 || cellWidth <= 0 || cellHeight <= 0) {
    return {
      cols: 1,
      rowCount: 0,
      startRow: 0,
      endRow: 0,
      startIndex: 0,
      endIndex: 0,
      totalHeight: 0,
      offsetY: 0,
    };
  }
  const cols = Math.max(1, Math.floor(Math.max(cellWidth, viewportWidth) / cellWidth));
  const rowCount = Math.ceil(totalCount / cols);
  const safeScroll = Math.max(0, scrollTop);
  const safeViewport = Math.max(cellHeight, viewportHeight);
  const firstRow = Math.floor(safeScroll / cellHeight);
  const visibleRows = Math.ceil(safeViewport / cellHeight);
  const startRow = Math.max(0, firstRow - overscan);
  const endRow = Math.min(rowCount, firstRow + visibleRows + overscan);
  return {
    cols,
    rowCount,
    startRow,
    endRow,
    startIndex: Math.min(totalCount, startRow * cols),
    endIndex: Math.min(totalCount, endRow * cols),
    totalHeight: rowCount * cellHeight,
    offsetY: startRow * cellHeight,
  };
}
