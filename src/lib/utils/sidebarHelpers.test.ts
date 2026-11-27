import { describe, expect, it } from 'vitest';
import { QUICK_KIND_PATHS, resolveTabIconKind } from './sidebarHelpers';

const QUICK_ACCESS = [
  { id: 'desktop', name: 'Desktop', path: 'C:\\Users\\alice\\Desktop', kind: 'desktop' },
  { id: 'downloads', name: 'Downloads', path: 'C:\\Users\\alice\\Downloads', kind: 'downloads' },
  { id: 'documents', name: 'Documents', path: 'C:\\Users\\alice\\Documents', kind: 'documents' },
  { id: 'unknown', name: 'Unknown', path: 'C:\\Users\\alice\\Custom', kind: 'nonexistent' },
];

describe('resolveTabIconKind', () => {
  it('returns drive for empty paths and drive roots', () => {
    for (const sample of ['', '   ', 'C:\\', 'd:', 'E:\\', 'f:\\\\']) {
      const kind = resolveTabIconKind(sample, QUICK_ACCESS);
      expect(kind).toBe('drive');
      expect(QUICK_KIND_PATHS[kind]).toBeTruthy();
    }
  });

  it('matches Known Folders case-insensitively and ignoring trailing slashes', () => {
    expect(resolveTabIconKind('C:\\Users\\alice\\Downloads', QUICK_ACCESS)).toBe('downloads');
    expect(resolveTabIconKind('c:\\users\\alice\\desktop\\', QUICK_ACCESS)).toBe('desktop');
    expect(resolveTabIconKind('c:/users/alice/documents', QUICK_ACCESS)).toBe('documents');
    expect(QUICK_KIND_PATHS[resolveTabIconKind('C:\\Users\\alice\\Downloads', QUICK_ACCESS)]).toBeTruthy();
  });

  it('falls back to folder for regular directories or unknown quick access kinds', () => {
    const regular = resolveTabIconKind('D:\\Work\\luna-explorer', QUICK_ACCESS);
    const unknownKind = resolveTabIconKind('C:\\Users\\alice\\Custom', QUICK_ACCESS);
    expect(regular).toBe('folder');
    expect(unknownKind).toBe('folder');
    expect(QUICK_KIND_PATHS[regular]).toBeTruthy();
  });
});
