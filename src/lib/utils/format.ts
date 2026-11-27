import type { DirSizeItem, FileEntry, SortDirection, SortKey } from '../api';

const UNITS = ['B', 'KB', 'MB', 'GB', 'TB'] as const;
const viCollator = new Intl.Collator('vi', { numeric: true, sensitivity: 'base' });
const dateFormatters = new Map<string, Intl.DateTimeFormat>();
const numberFormatters = new Map<string, Intl.NumberFormat>();

function getDateFormatter(locale: string): Intl.DateTimeFormat {
  let formatter = dateFormatters.get(locale);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat(locale, {
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      hour12: false,
    });
    dateFormatters.set(locale, formatter);
  }
  return formatter;
}

function getNumberFormatter(locale: string): Intl.NumberFormat {
  let formatter = numberFormatters.get(locale);
  if (!formatter) {
    formatter = new Intl.NumberFormat(locale);
    numberFormatters.set(locale, formatter);
  }
  return formatter;
}

export interface BreadcrumbSegment {
  label: string;
  path: string;
}

export function formatSize(bytes: number, isDir: boolean, locale = 'vi-VN'): string {
  void locale;
  if (isDir) {
    return '';
  }
  if (bytes <= 0) {
    return '0 B';
  }
  let value = bytes;
  let unitIdx = 0;
  while (value >= 1024 && unitIdx < UNITS.length - 1) {
    value /= 1024;
    unitIdx += 1;
  }
  const rounded = unitIdx === 0 ? String(value) : Number(value.toFixed(1)).toString();
  return `${rounded} ${UNITS[unitIdx]}`;
}

export function formatBytesAlways(bytes: number, locale = 'vi-VN'): string {
  return formatSize(Math.max(0, bytes), false, locale);
}

export function formatCount(count: number, locale = 'vi-VN'): string {
  if (!Number.isFinite(count) || count <= 0) {
    return '0';
  }
  return getNumberFormatter(locale).format(Math.trunc(count));
}

export function formatPercent(percent: number, locale = 'vi-VN'): string {
  void locale;
  const clamped = Number.isFinite(percent) ? Math.min(100, Math.max(0, percent)) : 0;
  return `${clamped.toFixed(1)}%`;
}

export function formatDate(unixMs: number, locale = 'vi-VN'): string {
  if (unixMs <= 0) {
    return '';
  }
  return getDateFormatter(locale).format(new Date(unixMs));
}

export function formatType(
  entry: Pick<FileEntry, 'isDir' | 'ext'>,
  folderLabel = 'Thư mục',
  fileLabel = 'Tệp',
): string {
  if (entry.isDir) {
    return folderLabel;
  }
  return entry.ext ? entry.ext.toUpperCase() : fileLabel;
}

function compareByKey(
  a: FileEntry,
  b: FileEntry,
  key: SortKey,
  sizeMap?: ReadonlyMap<string, DirSizeItem>,
): number {
  switch (key) {
    case 'name':
      return viCollator.compare(a.name, b.name);
    case 'modified':
      return a.modified - b.modified;
    case 'ext':
      return viCollator.compare(a.ext, b.ext);
    case 'size': {
      const sa = a.isDir ? (sizeMap?.get(a.name)?.size ?? a.size) : a.size;
      const sb = b.isDir ? (sizeMap?.get(b.name)?.size ?? b.size) : b.size;
      return sa - sb;
    }
    case 'allocated': {
      const aa = sizeMap?.get(a.name)?.allocated ?? a.size;
      const ab = sizeMap?.get(b.name)?.allocated ?? b.size;
      return aa - ab;
    }
    case 'files': {
      const fa = a.isDir ? (sizeMap?.get(a.name)?.files ?? 0) : 1;
      const fb = b.isDir ? (sizeMap?.get(b.name)?.files ?? 0) : 1;
      return fa - fb;
    }
    case 'folders': {
      const da = a.isDir ? (sizeMap?.get(a.name)?.folders ?? 0) : 0;
      const db = b.isDir ? (sizeMap?.get(b.name)?.folders ?? 0) : 0;
      return da - db;
    }
    case 'percent': {
      const pa = sizeMap?.get(a.name)?.size ?? a.size;
      const pb = sizeMap?.get(b.name)?.size ?? b.size;
      return pa - pb;
    }
  }
}

export function sortEntries(
  entries: readonly FileEntry[],
  key: SortKey,
  dir: SortDirection,
  sizeMap?: ReadonlyMap<string, DirSizeItem>,
): FileEntry[] {
  const sign = dir === 'asc' ? 1 : -1;
  return [...entries].sort((a, b) => {
    if (a.isDir !== b.isDir) {
      return a.isDir ? -1 : 1;
    }
    const primary = compareByKey(a, b, key, sizeMap) * sign;
    if (primary !== 0) {
      return primary;
    }
    return viCollator.compare(a.name, b.name) * sign;
  });
}

export function normalizeDisplayPath(raw: string): string {
  const cleaned = raw.trim().replace(/\//g, '\\');
  if (!cleaned) {
    return '';
  }
  if (/^[a-zA-Z]:$/.test(cleaned)) {
    return `${cleaned.toUpperCase()}\\`;
  }
  if (/^[a-zA-Z]:\\/.test(cleaned)) {
    const drive = cleaned[0].toUpperCase();
    const rest = cleaned.slice(2).replace(/\\+$/, '') || '\\';
    return `${drive}:${rest}`;
  }
  return cleaned.replace(/\\+$/, '') || cleaned;
}

export function joinPath(dir: string, name: string): string {
  const cleanDir = dir.endsWith('\\') ? dir : `${dir}\\`;
  return `${cleanDir}${name}`;
}

/** Returns display name for an entry respecting the `showExtensions` setting. */
export function displayEntryName(
  entry: Pick<FileEntry, 'name' | 'isDir'>,
  showExtensions: boolean,
): string {
  if (showExtensions || entry.isDir) {
    return entry.name;
  }
  const dot = entry.name.lastIndexOf('.');
  return dot > 0 ? entry.name.slice(0, dot) : entry.name;
}

/** Extracts a concise tab label from a normalized directory path. */
export function tabTitleFromPath(rawPath: string, fallback: string): string {
  const norm = normalizeDisplayPath(rawPath);
  if (!norm) {
    return fallback;
  }
  if (/^[A-Z]:\\$/.test(norm)) {
    return norm;
  }
  const idx = norm.lastIndexOf('\\');
  return idx >= 0 && idx < norm.length - 1 ? norm.slice(idx + 1) : norm;
}

export function parentPath(rawPath: string): string | null {
  const path = normalizeDisplayPath(rawPath);
  if (!path || /^[A-Z]:\\$/.test(path)) {
    return null;
  }
  if (path.startsWith('\\\\')) {
    const parts = path.slice(2).split('\\').filter(Boolean);
    if (parts.length <= 2) {
      return null;
    }
    return `\\\\${parts.slice(0, -1).join('\\')}`;
  }
  const idx = path.lastIndexOf('\\');
  if (idx <= 2) {
    return `${path.slice(0, 2)}\\`;
  }
  return path.slice(0, idx);
}

export function splitBreadcrumbs(rawPath: string): BreadcrumbSegment[] {
  const path = normalizeDisplayPath(rawPath);
  if (!path) {
    return [];
  }
  if (path.startsWith('\\\\')) {
    const parts = path.slice(2).split('\\').filter(Boolean);
    if (parts.length < 2) {
      return [{ label: path, path }];
    }
    const root = `\\\\${parts[0]}\\${parts[1]}`;
    const segments: BreadcrumbSegment[] = [{ label: root, path: root }];
    let acc = root;
    for (const part of parts.slice(2)) {
      acc = `${acc}\\${part}`;
      segments.push({ label: part, path: acc });
    }
    return segments;
  }
  if (/^[A-Z]:\\/.test(path)) {
    const drive = path.slice(0, 2);
    const segments: BreadcrumbSegment[] = [{ label: drive, path: `${drive}\\` }];
    const tail = path.slice(3).split('\\').filter(Boolean);
    let acc = drive;
    for (const part of tail) {
      acc = `${acc}\\${part}`;
      segments.push({ label: part, path: acc });
    }
    return segments;
  }
  return [{ label: path, path }];
}
