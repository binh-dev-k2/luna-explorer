import { describe, expect, it } from 'vitest';
import {
  calcHitRowRange,
  calcRubberBandRect,
  splitRenameSelectionRange,
} from './rubberband';

describe('rubberband helpers', () => {
  it('normalizes drag rectangle regardless of drag direction', () => {
    expect(calcRubberBandRect(100, 120, 40, 60)).toEqual({
      left: 40,
      top: 60,
      width: 60,
      height: 60,
    });
  });

  it('maps content vertical bounds to row index range', () => {
    expect(calcHitRowRange(30, 50, 28, 10)).toEqual({ start: 1, end: 2 });
    expect(calcHitRowRange(0, 10, 28, 0)).toBeNull();
  });

  it('selects filename stem without extension for non-dir files', () => {
    expect(splitRenameSelectionRange('document.pdf', false)).toEqual({ start: 0, end: 8 });
    expect(splitRenameSelectionRange('.gitignore', false)).toEqual({ start: 0, end: 10 });
    expect(splitRenameSelectionRange('My.Folder', true)).toEqual({ start: 0, end: 9 });
  });
});
