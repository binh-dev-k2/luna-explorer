import type { TranslationKey } from '../i18n/vi';

export type ColumnKey = 'name' | 'size' | 'allocated' | 'files' | 'folders' | 'percent' | 'modified';

export interface ColumnDef {
  key: ColumnKey;
  labelKey: TranslationKey;
  right: boolean;
  defaultWidth: number;
  minWidth: number;
  maxWidth: number;
  locked?: boolean;
}

export const COLUMN_DEFS: readonly ColumnDef[] = [
  { key: 'name', labelKey: 'colName', right: false, defaultWidth: 220, minWidth: 140, maxWidth: 900, locked: true },
  { key: 'size', labelKey: 'colSize', right: true, defaultWidth: 90, minWidth: 64, maxWidth: 220 },
  { key: 'allocated', labelKey: 'colAllocated', right: true, defaultWidth: 90, minWidth: 64, maxWidth: 220 },
  { key: 'files', labelKey: 'colFiles', right: true, defaultWidth: 72, minWidth: 52, maxWidth: 160 },
  { key: 'folders', labelKey: 'colFolders', right: true, defaultWidth: 72, minWidth: 52, maxWidth: 160 },
  { key: 'percent', labelKey: 'colPercent', right: true, defaultWidth: 116, minWidth: 56, maxWidth: 240 },
  { key: 'modified', labelKey: 'colModified', right: true, defaultWidth: 128, minWidth: 88, maxWidth: 240 },
];

export const COLUMN_BY_KEY: Readonly<Record<ColumnKey, ColumnDef>> = Object.fromEntries(
  COLUMN_DEFS.map((c) => [c.key, c]),
) as Record<ColumnKey, ColumnDef>;

const AUTO_HIDE_ORDER: readonly ColumnKey[] = ['allocated', 'folders', 'files', 'modified', 'percent'];
const STORAGE_KEY = 'luna.columns.v1';

type VisibleMap = Record<ColumnKey, boolean>;
type WidthMap = Record<ColumnKey, number>;

interface PersistedColumns {
  visible?: ColumnKey[];
  widths?: Partial<Record<ColumnKey, number>>;
}

function defaultVisibleMap(): VisibleMap {
  return { name: true, size: true, allocated: true, files: true, folders: true, percent: true, modified: true };
}

function defaultWidthMap(): WidthMap {
  return {
    name: COLUMN_BY_KEY.name.defaultWidth,
    size: COLUMN_BY_KEY.size.defaultWidth,
    allocated: COLUMN_BY_KEY.allocated.defaultWidth,
    files: COLUMN_BY_KEY.files.defaultWidth,
    folders: COLUMN_BY_KEY.folders.defaultWidth,
    percent: COLUMN_BY_KEY.percent.defaultWidth,
    modified: COLUMN_BY_KEY.modified.defaultWidth,
  };
}

function clampWidth(def: ColumnDef, raw: number): number {
  const finite = Number.isFinite(raw) ? raw : def.defaultWidth;
  return Math.round(Math.min(def.maxWidth, Math.max(def.minWidth, finite)));
}

function readPersisted(): { visible: VisibleMap; widths: WidthMap } {
  const visible = defaultVisibleMap();
  const widths = defaultWidthMap();
  if (typeof window === 'undefined' || typeof localStorage === 'undefined') return { visible, widths };
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { visible, widths };
    const parsed = JSON.parse(raw) as PersistedColumns;
    if (Array.isArray(parsed.visible)) {
      const allowed = new Set<ColumnKey>(parsed.visible);
      for (const def of COLUMN_DEFS) visible[def.key] = def.locked ? true : allowed.has(def.key);
    }
    if (parsed.widths && typeof parsed.widths === 'object') {
      for (const def of COLUMN_DEFS) {
        const w = parsed.widths[def.key];
        if (typeof w === 'number') widths[def.key] = clampWidth(def, w);
      }
    }
  } catch {
    // Ignore malformed persisted column settings.
  }
  return { visible, widths };
}

function persistState(visible: VisibleMap, widths: WidthMap): void {
  if (typeof window === 'undefined' || typeof localStorage === 'undefined') return;
  try {
    const payload: PersistedColumns = {
      visible: COLUMN_DEFS.filter((c) => visible[c.key]).map((c) => c.key),
      widths,
    };
    localStorage.setItem(STORAGE_KEY, JSON.stringify(payload));
  } catch {
    // Ignore storage write failures.
  }
}

/** Manages resizable column widths, visibility toggles, persistence, and responsive layout calculation. */
export function createColumnsStore() {
  const initial = readPersisted();
  let visible = $state<VisibleMap>(initial.visible);
  let widths = $state<WidthMap>(initial.widths);
  let activeDragKey = $state<ColumnKey | null>(null);
  let dragState: { key: ColumnKey; startX: number; startWidth: number } | null = null;

  function save(): void {
    persistState(visible, widths);
  }

  function effectiveWidth(key: ColumnKey, paneWidth: number): number {
    const w = widths[key];
    return key === 'percent' && paneWidth > 0 && paneWidth < 430 ? Math.min(w, 48) : w;
  }

  function setWidth(key: ColumnKey, nextWidth: number): void {
    const def = COLUMN_BY_KEY[key];
    const clamped = clampWidth(def, nextWidth);
    if (widths[key] === clamped) return;
    widths = { ...widths, [key]: clamped };
    save();
  }

  const drag = {
    get activeKey() { return activeDragKey; },
    onPointerDown(key: ColumnKey, event: PointerEvent) {
      if (event.button !== 0 || key === 'name') return;
      event.stopPropagation();
      event.preventDefault();
      (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
      dragState = { key, startX: event.clientX, startWidth: widths[key] };
      activeDragKey = key;
    },
    onPointerMove(event: PointerEvent) {
      if (!dragState) return;
      setWidth(dragState.key, dragState.startWidth + (dragState.startX - event.clientX));
    },
    onPointerUp() {
      dragState = null;
      activeDragKey = null;
    },
  };

  return {
    defs: COLUMN_DEFS,
    byKey: COLUMN_BY_KEY,
    drag,
    isVisible(key: ColumnKey): boolean { return key === 'name' || visible[key]; },
    widthOf(key: ColumnKey): number { return widths[key]; },
    toggle(key: ColumnKey): void {
      if (COLUMN_BY_KEY[key].locked) return;
      visible = { ...visible, [key]: !visible[key] };
      save();
    },
    setWidth,
    resetWidth(key: ColumnKey): void { setWidth(key, COLUMN_BY_KEY[key].defaultWidth); },
    reset(): void {
      visible = defaultVisibleMap();
      widths = defaultWidthMap();
      save();
    },
    computeLayout(paneWidth: number): { visibleKeys: ColumnKey[]; visibleSet: ReadonlySet<ColumnKey>; gridTemplate: string } {
      let keys = COLUMN_DEFS.filter((c) => c.key === 'name' || visible[c.key]).map((c) => c.key);
      if (paneWidth > 0) {
        const gap = paneWidth < 580 ? 6 : 8;
        const padX = paneWidth < 580 ? 16 : 24;
        const neededWidth = (list: ColumnKey[]) =>
          130 + list.filter((k) => k !== 'name').reduce((acc, k) => acc + effectiveWidth(k, paneWidth), 0) +
          Math.max(0, list.length - 1) * gap + padX;
        for (const candidate of AUTO_HIDE_ORDER) {
          if (neededWidth(keys) <= paneWidth) break;
          if (keys.includes(candidate)) keys = keys.filter((k) => k !== candidate);
        }
      }
      return {
        visibleKeys: keys,
        visibleSet: new Set<ColumnKey>(keys),
        gridTemplate: keys.map((k) => (k === 'name' ? 'minmax(130px, 1fr)' : `${effectiveWidth(k, paneWidth)}px`)).join(' '),
      };
    },
  };
}

export type ColumnsStore = ReturnType<typeof createColumnsStore>;
