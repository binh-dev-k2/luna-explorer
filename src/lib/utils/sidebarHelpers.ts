import type { DriveInfo, QuickAccessItem } from '../api';
import type { createI18nStore } from '../i18n/index.svelte';
import { formatBytesAlways, normalizeDisplayPath } from './format';

type I18nStore = ReturnType<typeof createI18nStore>;

export const QUICK_KIND_PATHS: Record<string, string> = {
  desktop: 'M2 3h12v8H2zM6 11v2M10 11v2M4.5 13h7',
  downloads: 'M8 2v8M5 7l3 3 3-3M2.5 12.5h11',
  documents: 'M4 2h5.5L13 5.5V14H4zM9.5 2v3.5H13',
  pictures: 'M2 3h12v10H2zM3.5 11l3-3 2.5 2.5 2-2 2.5 2.5',
  music: 'M6 12.5a1.5 1.5 0 1 1-3 0 1.5 1.5 0 0 1 3 0zm6-1a1.5 1.5 0 1 1-3 0 1.5 1.5 0 0 1 3 0zM6 12.5V4l6-1.5v9',
  videos: 'M2.5 4h11v8h-11zM6.5 6.3 10 8l-3.5 1.7z',
  pin: 'M9.5 2 14 6.5l-1.5 1.5-.8-.4-2.4 2.4.4 2-1.2 1.2L5.5 10l-3 3-.5-.5 3-3-3.2-3 1.2-1.2 2 .4 2.4-2.4-.4-.8z',
  folder: 'M2 4.5a1 1 0 0 1 1-1h3.2l1.3 1.5H13a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1z',
  drive: 'M2.5 5h11l-1 6.5a1 1 0 0 1-1 .8h-7a1 1 0 0 1-1-.8zM4.5 9.5h2M9.5 9.5h2',
};

/** Resolves the sidebar/tab SVG icon key for a directory or drive path. */
export function resolveTabIconKind(
  rawPath: string,
  quickAccess: readonly Pick<QuickAccessItem, 'path' | 'kind'>[] = [],
): string {
  const trimmed = rawPath.trim();
  if (!trimmed) {
    return 'drive';
  }
  const match = quickAccess.find(
    (item) =>
      Object.prototype.hasOwnProperty.call(QUICK_KIND_PATHS, item.kind) &&
      isActiveNavPath(trimmed, item.path),
  );
  if (match) {
    return match.kind;
  }
  const normalized = normalizeDisplayPath(trimmed);
  if (/^[A-Za-z]:\\?$/.test(normalized)) {
    return 'drive';
  }
  return 'folder';
}

export function isActiveNavPath(currentPath: string, target: string): boolean {
  if (!currentPath || !target) return false;
  return (
    normalizeDisplayPath(currentPath).toLowerCase() ===
    normalizeDisplayPath(target).toLowerCase()
  );
}

export function isActiveDriveLetter(currentPath: string, letter: string): boolean {
  return currentPath.toUpperCase().startsWith(letter.toUpperCase());
}

export function driveUsagePercent(drive: DriveInfo): number {
  if (drive.total <= 0) return 0;
  return Math.min(100, Math.round(((drive.total - drive.free) / drive.total) * 100));
}

export function formatDriveLabel(drive: DriveInfo): string {
  return drive.label ? `${drive.label} (${drive.letter})` : drive.letter;
}

export function formatDriveTooltip(drive: DriveInfo, i18n: I18nStore): string {
  const base = formatDriveLabel(drive);
  if (drive.total <= 0) return `${base} · ${i18n.t('driveNotReady')}`;
  const freeInfo = i18n.t('driveFreeOf', {
    free: formatBytesAlways(drive.free, i18n.intlLocale),
    total: formatBytesAlways(drive.total, i18n.intlLocale),
  });
  return drive.fsType ? `${base} · ${freeInfo} · ${drive.fsType}` : `${base} · ${freeInfo}`;
}
