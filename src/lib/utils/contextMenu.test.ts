import { describe, expect, it } from 'vitest';
import { en } from '../i18n/en';
import type { ContextMenuState } from '../stores/fileActions.svelte';
import { buildContextMenuGroups } from './contextMenu';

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
