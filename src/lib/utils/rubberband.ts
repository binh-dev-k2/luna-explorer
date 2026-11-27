import type { FileEntry } from '../api';
import type { SelectionStore } from '../stores/selection.svelte';

export interface RubberBandRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export function calcRubberBandRect(
  startX: number,
  startY: number,
  curX: number,
  curY: number,
): RubberBandRect {
  return {
    left: Math.min(startX, curX),
    top: Math.min(startY, curY),
    width: Math.abs(curX - startX),
    height: Math.abs(curY - startY),
  };
}

export function calcHitRowRange(
  topInContent: number,
  height: number,
  rowHeight: number,
  totalCount: number,
): { start: number; end: number } | null {
  if (totalCount <= 0 || rowHeight <= 0 || height < 0) {
    return null;
  }
  const bottom = topInContent + height;
  const rawStart = Math.floor(topInContent / rowHeight);
  const rawEnd = Math.floor(Math.max(0, bottom - 0.01) / rowHeight);
  if (rawEnd < 0 || rawStart >= totalCount) {
    return null;
  }
  return {
    start: Math.max(0, rawStart),
    end: Math.min(totalCount - 1, rawEnd),
  };
}

/** Manages pointer drag state for virtual list rubber-band multi-selection. */
export function createRubberBandController(opts: {
  rowHeight: number;
  canStart: () => boolean;
  getViewport: () => HTMLElement | undefined;
  getCount: () => number;
  getSelection: () => SelectionStore;
  onRect: (rect: RubberBandRect | null) => void;
}) {
  let drag: {
    x: number; y: number; additive: boolean; base: Set<number>; active: boolean; emptyClick: boolean;
  } | null = null;

  return {
    onPointerDown(e: PointerEvent) {
      const vp = opts.getViewport();
      if (e.button !== 0 || !vp || !opts.canStart()) return;
      vp.focus({ preventScroll: true });
      const r = vp.getBoundingClientRect();
      const emptyClick = e.target === vp || (e.target instanceof HTMLElement && e.target.classList.contains('spacer'));
      drag = {
        x: e.clientX - r.left, y: e.clientY - r.top + vp.scrollTop,
        additive: e.ctrlKey || e.metaKey, base: opts.getSelection().snapshot(), active: false, emptyClick,
      };
    },
    onPointerMove(e: PointerEvent) {
      const vp = opts.getViewport();
      if (!drag || !vp) return;
      const r = vp.getBoundingClientRect();
      const cx = Math.max(0, Math.min(r.width, e.clientX - r.left));
      const cy = Math.max(0, Math.min(r.height, e.clientY - r.top) + vp.scrollTop);
      if (!drag.active && Math.hypot(cx - drag.x, cy - drag.y) < 5) return;
      if (!drag.active) { drag.active = true; vp.setPointerCapture(e.pointerId); }
      const next = calcRubberBandRect(drag.x, drag.y, cx, cy);
      opts.onRect(next);
      const count = opts.getCount();
      const hit = calcHitRowRange(next.top, next.height, opts.rowHeight, count);
      if (hit) opts.getSelection().selectRange(hit.start, hit.end, count, drag.additive, drag.base);
    },
    onPointerUp() {
      if (drag && !drag.active && drag.emptyClick) opts.getSelection().clear();
      drag = null;
      opts.onRect(null);
    },
  };
}

export function splitRenameSelectionRange(
  name: string,
  isDir: boolean,
): { start: number; end: number } {
  if (isDir) {
    return { start: 0, end: name.length };
  }
  const dot = name.lastIndexOf('.');
  if (dot <= 0) {
    return { start: 0, end: name.length };
  }
  return { start: 0, end: dot };
}

export interface ListKeyHandlers {
  entries: readonly FileEntry[];
  selection: SelectionStore;
  pageSize: number;
  onScrollTo: (index: number) => void;
  onOpenEntry: (entry: FileEntry) => void;
  onStartRename: (index: number) => void;
  onDeleteRequest: (permanent: boolean) => void;
  onCopy?: () => void;
  onCut?: () => void;
  onPaste?: () => void;
  onNewFolder?: () => void;
}

export function handleFileListKey(event: KeyboardEvent, ctx: ListKeyHandlers): void {
  const { entries, selection, pageSize } = ctx;
  const key = event.key;
  const lower = key.toLowerCase();
  const accel = event.ctrlKey || event.metaKey;
  if (accel && !event.shiftKey && !event.altKey && lower === 'a') {
    event.preventDefault();
    selection.selectAll(entries.length);
  } else if (accel && !event.shiftKey && !event.altKey && lower === 'c' && ctx.onCopy) {
    event.preventDefault();
    ctx.onCopy();
  } else if (accel && !event.shiftKey && !event.altKey && lower === 'x' && ctx.onCut) {
    event.preventDefault();
    ctx.onCut();
  } else if (accel && !event.shiftKey && !event.altKey && lower === 'v' && ctx.onPaste) {
    event.preventDefault();
    ctx.onPaste();
  } else if (accel && event.shiftKey && !event.altKey && lower === 'n' && ctx.onNewFolder) {
    event.preventDefault();
    ctx.onNewFolder();
  } else if (key === 'ArrowDown') {
    event.preventDefault();
    ctx.onScrollTo(selection.moveFocus(1, entries.length, event.shiftKey));
  } else if (key === 'ArrowUp') {
    event.preventDefault();
    ctx.onScrollTo(selection.moveFocus(-1, entries.length, event.shiftKey));
  } else if (key === 'Home') {
    event.preventDefault();
    ctx.onScrollTo(selection.moveTo(0, entries.length, event.shiftKey));
  } else if (key === 'End') {
    event.preventDefault();
    ctx.onScrollTo(selection.moveTo(entries.length - 1, entries.length, event.shiftKey));
  } else if (key === 'PageDown') {
    event.preventDefault();
    ctx.onScrollTo(selection.moveFocus(pageSize, entries.length, event.shiftKey));
  } else if (key === 'PageUp') {
    event.preventDefault();
    ctx.onScrollTo(selection.moveFocus(-pageSize, entries.length, event.shiftKey));
  } else if (key === 'Enter' && selection.focusedIndex >= 0 && entries[selection.focusedIndex]) {
    event.preventDefault();
    ctx.onOpenEntry(entries[selection.focusedIndex]);
  } else if (key === 'F2' && selection.focusedIndex >= 0) {
    event.preventDefault();
    ctx.onStartRename(selection.focusedIndex);
  } else if (key === 'Delete' && selection.count > 0) {
    event.preventDefault();
    ctx.onDeleteRequest(event.shiftKey);
  } else if (key.length === 1 && !event.ctrlKey && !event.altKey && !event.metaKey) {
    const idx = selection.typeahead(key, entries);
    if (idx >= 0) ctx.onScrollTo(idx);
  }
}

/** Handles 2D arrow navigation in virtual thumbnail grid view, delegating shared keys to `handleFileListKey`. */
export function handleFileGridKey(
  event: KeyboardEvent,
  cols: number,
  ctx: Parameters<typeof handleFileListKey>[1],
): void {
  const delta =
    event.key === 'ArrowRight'
      ? 1
      : event.key === 'ArrowLeft'
        ? -1
        : event.key === 'ArrowDown'
          ? cols
          : event.key === 'ArrowUp'
            ? -cols
            : 0;
  if (delta !== 0 && ctx.entries.length > 0) {
    event.preventDefault();
    const base = ctx.selection.focusedIndex < 0 ? 0 : ctx.selection.focusedIndex;
    const next = Math.max(0, Math.min(ctx.entries.length - 1, base + delta));
    ctx.selection.click(next, { ctrl: false, shift: event.shiftKey }, ctx.entries.length);
    ctx.onScrollTo(next);
    return;
  }
  handleFileListKey(event, ctx);
}

export function handleExplorerShortcut(
  event: KeyboardEvent,
  actions: {
    focusAddress: () => void;
    goBack: () => void;
    goForward: () => void;
    goUp: () => void;
    toggleSidebar?: () => void;
    onPaste?: () => void;
    onNewFile?: () => void;
    onNewFolder?: () => void;
    onNewTab?: () => void;
    onCloseTab?: () => void;
    onNextTab?: () => void;
    onPrevTab?: () => void;
    onTogglePreview?: () => void;
    onToggleSearch?: () => void;
  },
): void {
  const target = event.target as HTMLElement | null;
  const inInput = target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA';
  const lower = event.key.toLowerCase();
  const accel = event.ctrlKey || event.metaKey;

  if ((event.ctrlKey && lower === 'l') || (event.altKey && lower === 'd')) {
    event.preventDefault();
    actions.focusAddress();
    return;
  }
  if (inInput || event.defaultPrevented) return;

  if (accel && !event.shiftKey && !event.altKey && lower === 'f' && actions.onToggleSearch) {
    event.preventDefault();
    actions.onToggleSearch();
  } else if (accel && !event.shiftKey && !event.altKey && lower === 't' && actions.onNewTab) {
    event.preventDefault();
    actions.onNewTab();
  } else if (accel && !event.shiftKey && !event.altKey && lower === 'w' && actions.onCloseTab) {
    event.preventDefault();
    actions.onCloseTab();
  } else if (event.ctrlKey && !event.altKey && event.key === 'Tab') {
    event.preventDefault();
    if (event.shiftKey) actions.onPrevTab?.();
    else actions.onNextTab?.();
  } else if (event.altKey && !accel && !event.shiftKey && lower === 'p' && actions.onTogglePreview) {
    event.preventDefault();
    actions.onTogglePreview();
  } else if (accel && !event.shiftKey && !event.altKey && lower === 'b' && actions.toggleSidebar) {
    event.preventDefault();
    actions.toggleSidebar();
  } else if (accel && !event.shiftKey && !event.altKey && lower === 'v' && actions.onPaste) {
    event.preventDefault();
    actions.onPaste();
  } else if (accel && event.altKey && !event.shiftKey && lower === 'n' && actions.onNewFile) {
    event.preventDefault();
    actions.onNewFile();
  } else if (accel && event.shiftKey && !event.altKey && lower === 'n' && actions.onNewFolder) {
    event.preventDefault();
    actions.onNewFolder();
  } else if (event.altKey && event.key === 'ArrowLeft') {
    event.preventDefault();
    actions.goBack();
  } else if (event.altKey && event.key === 'ArrowRight') {
    event.preventDefault();
    actions.goForward();
  } else if (event.altKey && event.key === 'ArrowUp') {
    event.preventDefault();
    actions.goUp();
  } else if (event.key === 'Backspace') {
    event.preventDefault();
    actions.goBack();
  }
}
