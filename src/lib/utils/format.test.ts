import { describe, expect, it } from 'vitest';
import type { DirSizeItem, FileEntry } from '../api';
import {
  formatBytesAlways,
  formatCount,
  formatDate,
  formatPercent,
  formatSize,
  formatType,
  joinPath,
  parentPath,
  sortEntries,
  splitBreadcrumbs,
} from './format';

function makeEntry(overrides: Partial<FileEntry>): FileEntry {
  return {
    name: 'item',
    isDir: false,
    size: 0,
    modified: 1_700_000_000_000,
    created: 1_700_000_000_000,
    attrs: 0,
    ext: '',
    ...overrides,
  };
}

describe('formatSize', () => {
  it('returns empty string for directories', () => {
    expect(formatSize(0, true)).toBe('');
    expect(formatSize(1024, true)).toBe('');
  });

  it('formats byte units cleanly', () => {
    expect(formatSize(0, false)).toBe('0 B');
    expect(formatSize(512, false)).toBe('512 B');
    expect(formatSize(1024, false)).toBe('1 KB');
    expect(formatSize(1536, false)).toBe('1.5 KB');
    expect(formatSize(1048576, false)).toBe('1 MB');
    expect(formatSize(1073741824, false)).toBe('1 GB');
  });
});

describe('formatDate and formatType', () => {
  it('returns empty string for non-positive timestamp', () => {
    expect(formatDate(0)).toBe('');
    expect(formatDate(-10)).toBe('');
  });

  it('formats non-zero timestamps into readable text', () => {
    expect(formatDate(1_700_000_000_000).length).toBeGreaterThan(8);
  });

  it('formats directory and file types', () => {
    expect(formatType(makeEntry({ isDir: true, ext: '' }))).toBe('Thư mục');
    expect(formatType(makeEntry({ isDir: false, ext: 'pdf' }))).toBe('PDF');
    expect(formatType(makeEntry({ isDir: false, ext: '' }))).toBe('Tệp');
  });
});

describe('sortEntries', () => {
  it('always puts directories before files and uses natural numeric ordering', () => {
    const items = [
      makeEntry({ name: 'file10.txt', size: 10 }),
      makeEntry({ name: 'file2.txt', size: 20 }),
      makeEntry({ name: 'Folder10', isDir: true }),
      makeEntry({ name: 'Folder2', isDir: true }),
      makeEntry({ name: 'Báo cáo.txt', size: 5 }),
    ];

    const asc = sortEntries(items, 'name', 'asc');
    expect(asc.map((e) => e.name)).toEqual([
      'Folder2',
      'Folder10',
      'Báo cáo.txt',
      'file2.txt',
      'file10.txt',
    ]);

    const desc = sortEntries(items, 'name', 'desc');
    expect(desc.map((e) => e.name)).toEqual([
      'Folder10',
      'Folder2',
      'file10.txt',
      'file2.txt',
      'Báo cáo.txt',
    ]);
  });

  it('sorts by size keeping directories first and does not mutate source array', () => {
    const items = [
      makeEntry({ name: 'big.bin', size: 500 }),
      makeEntry({ name: 'dir', isDir: true, size: 0 }),
      makeEntry({ name: 'small.bin', size: 10 }),
    ];
    const snapshot = items.map((e) => e.name);
    const sorted = sortEntries(items, 'size', 'desc');
    expect(sorted.map((e) => e.name)).toEqual(['dir', 'big.bin', 'small.bin']);
    expect(items.map((e) => e.name)).toEqual(snapshot);
  });
});

describe('path helpers', () => {
  it('joins drive roots and subfolders without duplicate separators', () => {
    expect(joinPath('C:\\', 'Windows')).toBe('C:\\Windows');
    expect(joinPath('C:\\Windows', 'System32')).toBe('C:\\Windows\\System32');
    expect(joinPath('C:\\Windows\\', 'notepad.exe')).toBe('C:\\Windows\\notepad.exe');
  });

  it('computes parentPath and stops at drive or UNC root', () => {
    expect(parentPath('C:\\')).toBeNull();
    expect(parentPath('C:')).toBeNull();
    expect(parentPath('C:\\Windows')).toBe('C:\\');
    expect(parentPath('C:\\Windows\\System32')).toBe('C:\\Windows');
    expect(parentPath('\\\\server\\share')).toBeNull();
    expect(parentPath('\\\\server\\share\\docs')).toBe('\\\\server\\share');
  });

  it('splits Windows paths and UNC paths into breadcrumbs', () => {
    expect(splitBreadcrumbs('C:\\Windows\\System32')).toEqual([
      { label: 'C:', path: 'C:\\' },
      { label: 'Windows', path: 'C:\\Windows' },
      { label: 'System32', path: 'C:\\Windows\\System32' },
    ]);

    expect(splitBreadcrumbs('\\\\server\\share\\docs')).toEqual([
      { label: '\\\\server\\share', path: '\\\\server\\share' },
      { label: 'docs', path: '\\\\server\\share\\docs' },
    ]);
  });
});

describe('extended TreeSize and locale formatting', () => {
  it('formats formatBytesAlways, formatCount, formatPercent, and localized type/date', () => {
    expect(formatBytesAlways(0)).toBe('0 B');
    expect(formatBytesAlways(-50)).toBe('0 B');
    expect(formatBytesAlways(1536)).toBe('1.5 KB');

    expect(formatCount(0)).toBe('0');
    expect(formatCount(-3)).toBe('0');
    expect(formatCount(12345, 'en-US')).toBe('12,345');
    expect(formatCount(12345, 'vi-VN')).toBe('12.345');

    expect(formatPercent(0)).toBe('0.0%');
    expect(formatPercent(-5)).toBe('0.0%');
    expect(formatPercent(45.67)).toBe('45.7%');
    expect(formatPercent(120)).toBe('100.0%');

    expect(formatType(makeEntry({ isDir: true, ext: '' }), 'Folder', 'File')).toBe('Folder');
    expect(formatType(makeEntry({ isDir: false, ext: '' }), 'Folder', 'File')).toBe('File');
    expect(formatDate(1_700_000_000_000, 'en-US').length).toBeGreaterThan(8);
  });

  it('sorts directories and files using sizeMap for size, allocated, files, folders, and percent', () => {
    const items = [
      makeEntry({ name: 'BigDir', isDir: true }),
      makeEntry({ name: 'SmallDir', isDir: true }),
      makeEntry({ name: 'note.txt', size: 120 }),
    ];
    const sizeMap = new Map<string, DirSizeItem>([
      ['BigDir', { name: 'BigDir', size: 5000, allocated: 4096, files: 2, folders: 5, scanning: false }],
      ['SmallDir', { name: 'SmallDir', size: 500, allocated: 8192, files: 10, folders: 1, scanning: false }],
    ]);

    expect(sortEntries(items, 'size', 'desc', sizeMap).map((e) => e.name)).toEqual([
      'BigDir',
      'SmallDir',
      'note.txt',
    ]);
    expect(sortEntries(items, 'allocated', 'desc', sizeMap).map((e) => e.name)).toEqual([
      'SmallDir',
      'BigDir',
      'note.txt',
    ]);
    expect(sortEntries(items, 'files', 'desc', sizeMap).map((e) => e.name)).toEqual([
      'SmallDir',
      'BigDir',
      'note.txt',
    ]);
    expect(sortEntries(items, 'folders', 'desc', sizeMap).map((e) => e.name)).toEqual([
      'BigDir',
      'SmallDir',
      'note.txt',
    ]);
    expect(sortEntries(items, 'percent', 'asc', sizeMap).map((e) => e.name)).toEqual([
      'SmallDir',
      'BigDir',
      'note.txt',
    ]);
  });

  it('formats display names with optional extension hiding and concise tab titles', async () => {
    const { displayEntryName, tabTitleFromPath } = await import('./format');
    expect(displayEntryName({ name: 'report.pdf', isDir: false }, true)).toBe('report.pdf');
    expect(displayEntryName({ name: 'report.pdf', isDir: false }, false)).toBe('report');
    expect(displayEntryName({ name: '.gitignore', isDir: false }, false)).toBe('.gitignore');
    expect(displayEntryName({ name: 'v1.2', isDir: true }, false)).toBe('v1.2');
    expect(tabTitleFromPath('', 'Drives')).toBe('Drives');
    expect(tabTitleFromPath('C:\\', 'Drives')).toBe('C:\\');
    expect(tabTitleFromPath('D:\\Work\\luna-explorer', 'Drives')).toBe('luna-explorer');
  });
});
