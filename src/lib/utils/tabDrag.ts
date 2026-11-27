export interface DragRect {
  left: number;
  right: number;
  width: number;
}

export interface SwapStep {
  toIndex: number;
  anchorDelta: number;
}

/** Checks if `pointerX` crossed an adjacent tab midpoint and returns the next swap index and anchor shift. */
export function findSwapStep(
  rects: readonly DragRect[],
  dragIdx: number,
  pointerX: number,
  gap = 4,
): SwapStep | null {
  if (dragIdx < 0 || dragIdx >= rects.length) return null;
  if (dragIdx < rects.length - 1) {
    const rightTab = rects[dragIdx + 1];
    if (pointerX > (rightTab.left + rightTab.right) / 2) {
      return { toIndex: dragIdx + 1, anchorDelta: rightTab.width + gap };
    }
  }
  if (dragIdx > 0) {
    const leftTab = rects[dragIdx - 1];
    if (pointerX < (leftTab.left + leftTab.right) / 2) {
      return { toIndex: dragIdx - 1, anchorDelta: -(leftTab.width + gap) };
    }
  }
  return null;
}
