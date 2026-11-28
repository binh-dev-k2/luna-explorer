import type { BreadcrumbSegment } from './format';

export interface CompactBreadcrumbs {
  root: BreadcrumbSegment | null;
  hidden: BreadcrumbSegment[];
  tail: BreadcrumbSegment[];
}

export interface CompactOptions {
  measureLabel?: (label: string) => number;
  crumbPadX?: number;
  sepWidth?: number;
  ellipsisWidth?: number;
  minTailReserve?: number;
}

const DEFAULT_CHAR_WIDTH = 7.4;

export function createLabelMeasurer(defaultFont = '500 13px system-ui, sans-serif'): {
  measure: (label: string) => number;
  setFont: (font: string) => void;
} {
  let activeFont = defaultFont;
  let ctx: CanvasRenderingContext2D | null | undefined;
  const cache = new Map<string, number>();

  return {
    setFont(font: string) {
      const trimmed = font.trim();
      if (trimmed && trimmed !== activeFont) {
        activeFont = trimmed;
        cache.clear();
      }
    },
    measure(label: string): number {
      const cached = cache.get(label);
      if (cached !== undefined) return cached;
      if (ctx === undefined && typeof document !== 'undefined') {
        ctx = document.createElement('canvas').getContext('2d');
      }
      let width = label.length * DEFAULT_CHAR_WIDTH;
      if (ctx) {
        ctx.font = activeFont;
        width = ctx.measureText(label).width;
      }
      if (cache.size > 500) cache.clear();
      cache.set(label, width);
      return width;
    },
  };
}

/**
 * Dynamically collapses older middle breadcrumb segments behind an overflow trigger
 * while preserving the drive/UNC root (when space allows) and the rightmost folders.
 */
export function compactBreadcrumbs(
  crumbs: readonly BreadcrumbSegment[],
  availableWidth: number,
  opts: CompactOptions = {},
): CompactBreadcrumbs {
  if (crumbs.length === 0) return { root: null, hidden: [], tail: [] };
  if (crumbs.length === 1) return { root: crumbs[0], hidden: [], tail: [] };

  const measureLabel = opts.measureLabel ?? ((label: string) => label.length * DEFAULT_CHAR_WIDTH);
  const crumbPadX = opts.crumbPadX ?? 16;
  const sepWidth = opts.sepWidth ?? 14;
  const ellipsisWidth = opts.ellipsisWidth ?? 28;
  const minTailReserve = opts.minTailReserve ?? 72;

  const widths = crumbs.map((c) => Math.ceil(measureLabel(c.label)) + crumbPadX);
  const budget = Math.max(0, availableWidth - 12);
  const fullWidth = widths.reduce((sum, w) => sum + w, 0) + (crumbs.length - 1) * sepWidth;

  if (availableWidth <= 0 || crumbs.length <= 2 || fullWidth <= budget) {
    return { root: crumbs[0], hidden: [], tail: crumbs.slice(1) };
  }

  const lastIdx = crumbs.length - 1;
  const canShowRoot = widths[0] + sepWidth + ellipsisWidth + sepWidth + minTailReserve <= budget;
  if (!canShowRoot) {
    return { root: null, hidden: crumbs.slice(0, lastIdx), tail: [crumbs[lastIdx]] };
  }

  let used = widths[0] + sepWidth + ellipsisWidth + sepWidth + widths[lastIdx];
  let tailStart = lastIdx;
  for (let i = lastIdx - 1; i >= 1; i -= 1) {
    if (used + sepWidth + widths[i] <= budget) {
      used += sepWidth + widths[i];
      tailStart = i;
    } else {
      break;
    }
  }

  if (tailStart <= 1) {
    return { root: crumbs[0], hidden: [], tail: crumbs.slice(1) };
  }
  return {
    root: crumbs[0],
    hidden: crumbs.slice(1, tailStart),
    tail: crumbs.slice(tailStart),
  };
}
