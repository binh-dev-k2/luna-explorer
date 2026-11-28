import { describe, expect, it } from 'vitest';
import type { ShellMenuItem } from '../api';
import { en } from '../i18n/en';
import type { ContextMenuState } from '../stores/fileActions.svelte';
import { buildContextMenuGroups, partitionShellItems } from './contextMenu';

const t = (k: keyof typeof en) => en[k];

function baseState(overrides: Partial<ContextMenuState> = {}): ContextMenuState {
  return {
    id: 1,
    x: 120,
    y: 240,
    dir: 'C:\\Work',
    names: [],
    isPinned: false,
    canOpen: false,
    canOpenInNewTab: false,
    canRename: false,
    hasSelection: false,
    showPin: true,
    terminalDir: 'C:\\Work',
    pinTarget: 'C:\\Work',
    copyPathTarget: 'C:\\Work',
    propertiesTarget: 'C:\\Work',
    ...overrides,
  };
}

describe('buildContextMenuGroups', () => {
  it('builds directory background menu with newFolder, refresh, paste, and Explorer fallback', () => {
    const groups = buildContextMenuGroups(baseState(), t);
    const ids = groups.flatMap((g) => g.map((i) => i.id));
    expect(ids).toEqual([
      'openTerminal',
      'copyPath',
      'togglePin',
      'paste',
      'newFile',
      'newFolder',
      'refresh',
      'properties',
      'moreOptions',
    ]);
    expect(ids).not.toContain('cut');
    expect(ids).not.toContain('recycle');
  });

  it('builds single-file selection menu with open, cut/copy/paste, rename, delete actions, and no folder pin', () => {
    const groups = buildContextMenuGroups(
      baseState({
        names: ['notes.txt'],
        canOpen: true,
        canRename: true,
        hasSelection: true,
        showPin: false,
        terminalDir: '',
        pinTarget: '',
        copyPathTarget: 'C:\\Work\\notes.txt',
        propertiesTarget: 'C:\\Work\\notes.txt',
      }),
      t,
    );
    const ids = groups.flatMap((g) => g.map((i) => i.id));
    expect(ids).toEqual([
      'open',
      'copyPath',
      'cut',
      'copy',
      'paste',
      'rename',
      'recycle',
      'deleteForever',
      'properties',
      'moreOptions',
    ]);
  });

  it('shows unpin label when folder target is pinned and omits properties for multi-selection', () => {
    const singlePinned = buildContextMenuGroups(
      baseState({
        names: ['src'],
        isPinned: true,
        canOpen: true,
        canRename: true,
        hasSelection: true,
        showPin: true,
        terminalDir: 'C:\\Work\\src',
        pinTarget: 'C:\\Work\\src',
      }),
      t,
    );
    const toggleItem = singlePinned.flatMap((g) => g).find((i) => i.id === 'togglePin');
    expect(toggleItem?.label).toBe(en.ctxUnpinFolder);

    const multi = buildContextMenuGroups(
      baseState({
        names: ['a.txt', 'b.txt'],
        hasSelection: true,
        showPin: false,
        terminalDir: '',
        pinTarget: '',
        propertiesTarget: '',
      }),
      t,
    );
    const multiIds = multi.flatMap((g) => g.map((i) => i.id));
    expect(multiIds).not.toContain('open');
    expect(multiIds).not.toContain('properties');
    expect(multiIds).toContain('moreOptions');
  });
});

function shellItem(id: number, label: string, opts: { disabled?: boolean; separator?: boolean; children?: ShellMenuItem[] } = {}): ShellMenuItem {
  return {
    id,
    label,
    icon: null,
    disabled: opts.disabled ?? false,
    separator: opts.separator ?? false,
    children: opts.children ?? [],
  };
}

describe('partitionShellItems', () => {
  it('promotes high-value tools in priority order without duplicating them in remaining', () => {
    const raw: ShellMenuItem[] = [
      shellItem(1, 'Edit'),
      shellItem(2, 'Print'),
      shellItem(3, 'Ask Copilot'),
      shellItem(4, 'WinRAR', { children: [shellItem(41, 'Extract Here')] }),
      shellItem(5, 'Edit in Notepad'),
      shellItem(6, 'Edit with Notepad++'),
      shellItem(7, 'Edit with IntelliJ IDEA'),
      shellItem(8, 'Add to Favorites'),
      shellItem(9, 'Share with Zalo'),
      shellItem(10, 'Open with', { children: [shellItem(101, 'Notepad')] }),
      shellItem(11, 'Share'),
      shellItem(12, 'Restore previous versions'),
      shellItem(13, 'Send to', { children: [shellItem(131, 'Desktop (create shortcut)')] }),
      shellItem(14, 'Create shortcut'),
    ];

    const res = partitionShellItems(raw);
    expect(res.promoted.map((i) => i.label)).toEqual([
      'Open with',
      'WinRAR',
      'Edit with Notepad++',
      'Edit with IntelliJ IDEA',
      'Send to',
    ]);
    expect(res.remaining.map((i) => i.label)).toEqual([
      'Edit',
      'Print',
      'Ask Copilot',
      'Edit in Notepad',
      'Add to Favorites',
      'Share with Zalo',
      'Share',
      'Restore previous versions',
      'Create shortcut',
    ]);
  });

  it('promotes Notepad fallback, 7-Zip, VS Code, Git Bash, and Vietnamese labels when within cap', () => {
    const raw: ShellMenuItem[] = [
      shellItem(1, '7-Zip'),
      shellItem(2, 'Open with Code'),
      shellItem(3, 'Edit in Notepad'),
      shellItem(4, 'Open Git Bash here'),
      shellItem(5, 'Gửi tới'),
      shellItem(6, 'Mở bằng'),
    ];

    const res = partitionShellItems(raw);
    expect(res.promoted.map((i) => i.label)).toEqual([
      'Mở bằng',
      '7-Zip',
      'Open with Code',
      'Open Git Bash here',
      'Gửi tới',
    ]);
    expect(res.remaining.map((i) => i.label)).toEqual(['Edit in Notepad']);
  });

  it('skips disabled candidates and cleans up adjacent/edge separators in remaining', () => {
    const raw: ShellMenuItem[] = [
      shellItem(0, '', { separator: true }),
      shellItem(1, 'WinRAR'),
      shellItem(0, '', { separator: true }),
      shellItem(0, '', { separator: true }),
      shellItem(2, 'Share'),
      shellItem(3, 'Edit with Notepad++', { disabled: true }),
      shellItem(4, 'Send to'),
      shellItem(0, '', { separator: true }),
    ];

    const res = partitionShellItems(raw);
    expect(res.promoted.map((i) => i.label)).toEqual(['WinRAR', 'Send to']);
    expect(res.remaining.map((i) => (i.separator ? '---' : i.label))).toEqual([
      'Share',
      'Edit with Notepad++',
    ]);
  });
});
