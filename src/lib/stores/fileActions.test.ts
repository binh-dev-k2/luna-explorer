import { describe, expect, it } from 'vitest';
import type { FileEntry } from '../api';
import { createFileActions } from './fileActions.svelte';
import { createSelectionStore } from './selection.svelte';
import { createExplorerStore, type DirTransport } from './tabs.svelte';

function file(name: string): FileEntry {
  return { name, isDir: false, size: 128, modified: 1000, created: 1000, attrs: 0, ext: 'txt' };
}

function createHarness(dirMap: Map<string, FileEntry[]>, delayPaths?: Map<string, Promise<void>>) {
  let listCalls = 0;
  const transport: DirTransport = {
    async listDir(path, requestId, onBatch) {
      listCalls += 1;
      const wait = delayPaths?.get(path.toLowerCase());
      if (wait) await wait;
      onBatch({ requestId, entries: dirMap.get(path) ?? [], done: true });
    },
    async cancelList() {},
  };
  const explorer = createExplorerStore(transport);
  const selection = createSelectionStore();
  const actions = createFileActions({ explorer, selection, runOp: (fn) => fn() });
  return { explorer, selection, actions, getListCalls: () => listCalls };
}

describe('createFileActions revealInFolder', () => {
  it('navigates to target directory, selects hit case-insensitively, and emits centered highlight reveal', async () => {
    const map = new Map<string, FileEntry[]>([
      ['C:\\Source', [file('a.txt')]],
      ['D:\\Projects\\Demo', [file('alpha.txt'), file('VOID_Spec.md'), file('zeta.txt')]],
    ]);
    const h = createHarness(map);
    await h.explorer.navigate('C:\\Source');

    await h.actions.revealInFolder('d:/Projects/Demo\\', 'void_spec.md');

    expect(h.explorer.path).toBe('D:\\Projects\\Demo');
    expect(h.selection.selectedNames(h.explorer.entries)).toEqual(['VOID_Spec.md']);
    expect(h.actions.revealRequest).toEqual({ seq: 1, index: 1, center: true, highlight: true });
  });

  it('selects and emits centered highlight reveal immediately when already inside target folder', async () => {
    const map = new Map<string, FileEntry[]>([
      ['C:\\Work', [file('first.txt'), file('target.log')]],
    ]);
    const h = createHarness(map);
    await h.explorer.navigate('C:\\Work');
    const callsBefore = h.getListCalls();

    await h.actions.revealInFolder('C:\\Work', 'TARGET.LOG');

    expect(h.getListCalls()).toBe(callsBefore);
    expect(h.selection.selectedNames(h.explorer.entries)).toEqual(['target.log']);
    expect(h.actions.revealRequest).toEqual({ seq: 1, index: 1, center: true, highlight: true });
  });

  it('ignores stale reveal if user navigates elsewhere before target directory loads', async () => {
    let releaseSlow!: () => void;
    const slowWait = new Promise<void>((r) => { releaseSlow = r; });
    const map = new Map<string, FileEntry[]>([
      ['C:\\Slow', [file('hit.txt')]],
      ['D:\\Other', [file('hit.txt'), file('other.txt')]],
    ]);
    const h = createHarness(map, new Map([['c:\\slow', slowWait]]));

    const revealPromise = h.actions.revealInFolder('C:\\Slow', 'hit.txt');
    await h.explorer.navigate('D:\\Other');
    releaseSlow();
    await revealPromise;

    expect(h.explorer.path).toBe('D:\\Other');
    expect(h.selection.count).toBe(0);
    expect(h.actions.revealRequest).toBeNull();
  });
});
