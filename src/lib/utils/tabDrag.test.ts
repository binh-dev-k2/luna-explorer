import { describe, expect, it } from 'vitest';
import { findSwapStep } from './tabDrag';

describe('findSwapStep', () => {
  const rects = [
    { left: 0, right: 100, width: 100 },
    { left: 104, right: 244, width: 140 },
    { left: 248, right: 348, width: 100 },
  ];

  it('swaps right when pointer crosses the right neighbor midpoint', () => {
    expect(findSwapStep(rects, 0, 173)).toBeNull();
    expect(findSwapStep(rects, 0, 175)).toEqual({ toIndex: 1, anchorDelta: 144 });
  });

  it('swaps left when pointer crosses the left neighbor midpoint', () => {
    expect(findSwapStep(rects, 1, 51)).toBeNull();
    expect(findSwapStep(rects, 1, 49)).toEqual({ toIndex: 0, anchorDelta: -104 });
  });

  it('returns null past list boundaries or for out-of-range indices', () => {
    expect(findSwapStep(rects, 0, -50)).toBeNull();
    expect(findSwapStep(rects, 2, 500)).toBeNull();
    expect(findSwapStep(rects, -1, 50)).toBeNull();
  });
});
