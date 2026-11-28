import {
  clipboardCopy, clipboardPaste, copyText, fileOp, openPath, openProperties,
  openTerminal, parseAppError, showContextMenu, type FileEntry,
} from '../api';
import type { createI18nStore } from '../i18n/index.svelte';
import type { FileOpsStore } from './fileOps.svelte';
import type { PinsStore } from './pins.svelte';
import type { SelectionStore } from './selection.svelte';
import type { SizeStore } from './sizes.svelte';
import type { ExplorerStore } from './tabs.svelte';
import { createShellMenuStore } from './shellMenu.svelte';
import { joinPath, normalizeDisplayPath } from '../utils/format';

export type ContextMenuActionId =
  | 'open'
  | 'openInNewTab'
  | 'cut'
  | 'copy'
  | 'paste'
  | 'rename'
  | 'newFile'
  | 'newFolder'
  | 'refresh'
  | 'copyPath'
  | 'openTerminal'
  | 'togglePin'
  | 'recycle'
  | 'deleteForever'
  | 'properties'
  | 'moreOptions';

export interface ContextMenuState {
  id: number;
  x: number;
  y: number;
  dir: string;
  names: string[];
  isPinned: boolean;
  canOpen: boolean;
  canOpenInNewTab: boolean;
  canRename: boolean;
  hasSelection: boolean;
  showPin: boolean;
  terminalDir: string;
  pinTarget: string;
  copyPathTarget: string;
  propertiesTarget: string;
}

export interface ContextDeps {
  pins: PinsStore;
  i18n: ReturnType<typeof createI18nStore>;
  onOpenInNewTab?: (path: string) => void;
}

export interface RevealRequest {
  seq: number;
  index: number;
  center?: boolean;
  highlight?: boolean;
}

export interface FileActionsDeps {
  explorer: ExplorerStore;
  selection: SelectionStore;
  sizes?: SizeStore;
  fileOps?: FileOpsStore;
  runOp: (task: () => Promise<void>) => Promise<void>;
}

const EMPTY_CUT_PATHS: ReadonlySet<string> = new Set();

function baseName(fullPath: string): string {
  const idx = fullPath.lastIndexOf('\\');
  return idx >= 0 ? fullPath.slice(idx + 1) : fullPath;
}

/** Coordinates clipboard copy/cut/paste, new folder creation, drag-drop copy, rename, and delete. */
export function createFileActions({ explorer, selection, sizes, fileOps, runOp }: FileActionsDeps) {
  let cutPaths = $state.raw<ReadonlySet<string>>(EMPTY_CUT_PATHS);
  let draggingOver = $state(false);
  let createDialogMode = $state<'folder' | 'file' | null>(null);
  let renamingIndex = $state<number | null>(null);
  let pendingPermanentPaths = $state<string[]>([]);
  let contextMenu = $state<ContextMenuState | null>(null);
  let revealRequest = $state<RevealRequest | null>(null);
  let revealSeq = 0;
  let nextMenuId = 0;

  function revealNames(names: readonly string[], opts?: { center?: boolean; highlight?: boolean }): number {
    const idx = selection.selectByNames(names, explorer.entries);
    if (idx >= 0) revealRequest = { seq: ++revealSeq, index: idx, center: opts?.center, highlight: opts?.highlight };
    return idx;
  }

  async function refreshAndRevealNew(before: ReadonlySet<string>, fallbackNames?: readonly string[]) {
    await explorer.refresh({ silent: true });
    const added = explorer.entries.filter((e) => !before.has(e.name.toLowerCase())).map((e) => e.name);
    if (added.length > 0) revealNames(added);
    else if (fallbackNames && fallbackNames.length > 0) selection.selectByNames(fallbackNames, explorer.entries);
  }

  const shellMenu = createShellMenuStore({
    runOp,
    refresh: async () => {
      const before = new Set(explorer.entries.map((e) => e.name.toLowerCase()));
      const prevSel = selection.selectedNames(explorer.entries);
      await refreshAndRevealNew(before, prevSel);
      if (explorer.path) sizes?.scheduleStart(explorer.path, 250, { preserve: true });
    },
  });

  function selectedFullPaths(): string[] {
    return selection.selectedIndices
      .map((i) => explorer.entries[i])
      .filter((e): e is FileEntry => Boolean(e))
      .map((e) => joinPath(explorer.path, e.name));
  }

  async function runTrackedBulk(opts: {
    kind: 'delete' | 'recycle' | 'copy';
    total: number;
    pending?: readonly string[];
    work: (opId: number | undefined) => Promise<number>;
    onSuccess: (count: number, finish: () => void) => Promise<void>;
  }) {
    const opId = fileOps?.begin(opts.kind, opts.total, opts.pending);
    return runOp(async () => {
      try {
        const count = await opts.work(opId);
        if (count === 0 && opts.total === 0) {
          if (opId !== undefined) fileOps?.dismiss(opId);
          return;
        }
        await opts.onSuccess(count, () => {
          if (opId !== undefined) fileOps?.complete(opId, count);
        });
      } catch (err) {
        const cancelled = parseAppError(err).code === 'CANCELLED';
        if (opId !== undefined) {
          if (cancelled) fileOps?.markCancelled(opId);
          else fileOps?.fail(opId);
        }
        await explorer.refresh({ silent: true });
        if (explorer.path) sizes?.scheduleStart(explorer.path, 200, { preserve: true });
        if (!cancelled) throw err;
      }
    });
  }

  function executeDeletePaths(paths: string[], permanent: boolean) {
    pendingPermanentPaths = [];
    const names = paths.map(baseName);
    const firstIdx = selection.selectedIndices[0] ?? selection.focusedIndex;
    selection.clear();
    return runTrackedBulk({
      kind: permanent ? 'delete' : 'recycle',
      total: paths.length,
      pending: paths,
      work: async (opId) => {
        await fileOp(permanent ? 'delete' : 'recycle', paths, undefined, opId);
        return paths.length;
      },
      onSuccess: async (_opCount, finish) => {
        explorer.optimisticRemove(names);
        sizes?.removeEntries(names);
        if (firstIdx >= 0) selection.focusNearest(firstIdx, explorer.entries.length);
        if (cutPaths.size > 0) cutPaths = EMPTY_CUT_PATHS;
        finish();
        await explorer.refresh({ silent: true });
        if (explorer.entries.length === 0) selection.clear();
        else if (firstIdx >= 0 && (selection.count === 0 || selection.focusedIndex >= explorer.entries.length)) {
          selection.focusNearest(firstIdx, explorer.entries.length);
        }
        if (explorer.path) sizes?.scheduleStart(explorer.path, 200, { preserve: true });
      },
    });
  }

  function copyPathsToClipboard(paths: string[], cut: boolean) {
    if (paths.length === 0) return;
    cutPaths = cut ? new Set(paths.map((p) => p.toLowerCase())) : EMPTY_CUT_PATHS;
    void runOp(() => clipboardCopy(paths, cut));
  }

  function pasteIntoDir(dest: string) {
    if (!dest) return;
    const before = new Set(explorer.entries.map((e) => e.name.toLowerCase()));
    const prevSel = selection.selectedNames(explorer.entries);
    void runTrackedBulk({
      kind: 'copy',
      total: 0,
      work: (opId) => clipboardPaste(dest, opId),
      onSuccess: async (_count, finish) => {
        cutPaths = EMPTY_CUT_PATHS;
        finish();
        await refreshAndRevealNew(before, prevSel);
        sizes?.scheduleStart(dest, 200, { preserve: true });
      },
    });
  }

  function openLegacyMenu(dir: string, names: string[], x: number, y: number, deps: ContextDeps) {
    const pinTarget = names.length === 0 ? dir : names.length === 1 ? joinPath(dir, names[0]) : '';
    const isPinned = Boolean(pinTarget && deps.pins.isPinned(pinTarget));
    const labels = {
      copyPath: deps.i18n.t('ctxCopyPath'),
      openTerminal: deps.i18n.t('ctxOpenTerminal'),
      pinFolder: deps.i18n.t('ctxPinFolder'),
      unpinFolder: deps.i18n.t('ctxUnpinFolder'),
      newFolder: deps.i18n.t('newFolder'),
    };
    void runOp(async () => {
      const res = await showContextMenu(dir, names, Math.round(x), Math.round(y), isPinned, labels);
      if (res.action === 'togglePin' && res.target) deps.pins.togglePin(res.target);
      else if (res.action === 'newFolder') createDialogMode = 'folder';
    });
  }

  return {
    get cutPaths() { return cutPaths; },
    get draggingOver() { return draggingOver; },
    get createDialogMode() { return createDialogMode; },
    get renamingIndex() { return renamingIndex; },
    get pendingPermanentPaths() { return pendingPermanentPaths; },
    get contextMenu() { return contextMenu; },
    get revealRequest() { return revealRequest; },
    get shellItems() { return shellMenu.items; },
    get shellLoading() { return shellMenu.loading; },
    get shellError() { return shellMenu.error; },
    setDraggingOver(over: boolean) { draggingOver = over; },
    startRename(idx: number) { renamingIndex = idx; },
    cancelRename() { renamingIndex = null; },
    openNewFolder() { if (explorer.path) createDialogMode = 'folder'; },
    openNewFile() { if (explorer.path) createDialogMode = 'file'; },
    cancelCreate() { createDialogMode = null; },
    cancelDelete() { pendingPermanentPaths = []; },
    closeContextMenu() {
      contextMenu = null;
      shellMenu.close();
    },
    openEntry(entry: FileEntry) {
      const full = joinPath(explorer.path, entry.name);
      return entry.isDir ? explorer.navigate(full) : runOp(() => openPath(full));
    },
    async revealInFolder(dir: string, name: string) {
      const normalizedDir = normalizeDisplayPath(dir);
      if (!normalizedDir || !name) return;
      const alreadyHere = explorer.status === 'ready' && explorer.path.toLowerCase() === normalizedDir.toLowerCase();
      if (alreadyHere) {
        if (revealNames([name], { center: true, highlight: true }) >= 0) return;
        await explorer.refresh({ silent: true });
        if (explorer.status !== 'ready' || explorer.path.toLowerCase() !== normalizedDir.toLowerCase()) return;
        revealNames([name], { center: true, highlight: true });
        return;
      }
      await explorer.navigate(normalizedDir);
      if (explorer.status !== 'ready' || explorer.path.toLowerCase() !== normalizedDir.toLowerCase()) return;
      revealNames([name], { center: true, highlight: true });
    },
    commitRename(entry: FileEntry, newName: string) {
      renamingIndex = null;
      return runOp(async () => {
        await fileOp('rename', [joinPath(explorer.path, entry.name)], newName);
        explorer.optimisticRename(entry.name, newName);
        sizes?.renameEntry(entry.name, newName);
        revealNames([newName]);
        await explorer.refresh({ silent: true });
        revealNames([newName]);
      });
    },
    executeDelete: executeDeletePaths,
    requestDelete(permanent: boolean) {
      const paths = selectedFullPaths();
      if (paths.length === 0) return;
      if (permanent) pendingPermanentPaths = paths;
      else void executeDeletePaths(paths, false);
    },
    copySelected() { copyPathsToClipboard(selectedFullPaths(), false); },
    cutSelected() { copyPathsToClipboard(selectedFullPaths(), true); },
    pasteIntoCurrent() { pasteIntoDir(explorer.path); },
    createItem(name: string) {
      const mode = createDialogMode;
      createDialogMode = null;
      const dir = explorer.path;
      if (!dir || !mode) return;
      const isDir = mode === 'folder';
      void runOp(async () => {
        await fileOp(isDir ? 'mkdir' : 'newFile', [dir], name);
        explorer.optimisticAddEntry(name, isDir);
        revealNames([name]);
        await explorer.refresh({ silent: true });
        revealNames([name]);
      });
    },
    dropFilesIntoCurrent(paths: string[]) {
      draggingOver = false;
      const dest = explorer.path;
      if (!dest || paths.length === 0) return;
      const before = new Set(explorer.entries.map((e) => e.name.toLowerCase()));
      const prevSel = selection.selectedNames(explorer.entries);
      void runTrackedBulk({
        kind: 'copy',
        total: paths.length,
        work: async (opId) => {
          await fileOp('copy', paths, dest, opId);
          return paths.length;
        },
        onSuccess: async (_count, finish) => {
          finish();
          await refreshAndRevealNew(before, prevSel);
          sizes?.scheduleStart(dest, 200, { preserve: true });
        },
      });
    },
    openContextMenu(names: string[], event: MouseEvent, deps: ContextDeps) {
      const dir = explorer.path;
      if (!dir) return;
      const x = Math.round(event.clientX);
      const y = Math.round(event.clientY);
      if (event.shiftKey) {
        contextMenu = null;
        shellMenu.close();
        openLegacyMenu(dir, names, x, y, deps);
        return;
      }
      const single = names.length === 1 ? explorer.entries.find((e) => e.name === names[0]) : undefined;
      const singlePath = names.length === 1 ? joinPath(dir, names[0]) : '';
      const pinTarget = names.length === 0 ? dir : single?.isDir ? singlePath : '';
      const terminalDir = names.length === 0 ? dir : single?.isDir ? singlePath : '';
      const copyPathTarget =
        names.length === 0 ? dir : names.map((n) => joinPath(dir, n)).join('\r\n');
      const propertiesTarget = names.length === 0 ? dir : singlePath;
      shellMenu.close();
      contextMenu = {
        id: ++nextMenuId,
        x,
        y,
        dir,
        names: [...names],
        isPinned: Boolean(pinTarget && deps.pins.isPinned(pinTarget)),
        canOpen: names.length === 1,
        canOpenInNewTab: Boolean(single?.isDir),
        canRename: names.length === 1,
        hasSelection: names.length > 0,
        showPin: Boolean(pinTarget),
        terminalDir,
        pinTarget,
        copyPathTarget,
        propertiesTarget,
      };
      shellMenu.ensureLoaded(dir, names);
    },
    requestShellAddons() {
      if (!contextMenu) return;
      shellMenu.ensureLoaded(contextMenu.dir, contextMenu.names);
    },
    runShellAction(cmdId: number) {
      contextMenu = null;
      shellMenu.invoke(cmdId);
    },
    runContextAction(id: ContextMenuActionId, deps: ContextDeps) {
      const m = contextMenu;
      if (!m) return;
      contextMenu = null;
      shellMenu.close();
      const targetPaths = m.names.map((n) => joinPath(m.dir, n));
      if (id === 'open') {
        const entry = explorer.entries.find((e) => e.name === m.names[0]);
        if (entry) void this.openEntry(entry);
      } else if (id === 'openInNewTab' && m.pinTarget) deps.onOpenInNewTab?.(m.pinTarget);
      else if (id === 'cut') copyPathsToClipboard(targetPaths, true);
      else if (id === 'copy') copyPathsToClipboard(targetPaths, false);
      else if (id === 'paste') pasteIntoDir(m.dir);
      else if (id === 'rename') {
        const idx = explorer.entries.findIndex((e) => e.name === m.names[0]);
        if (idx >= 0) renamingIndex = idx;
      } else if (id === 'newFile') createDialogMode = 'file';
      else if (id === 'newFolder') createDialogMode = 'folder';
      else if (id === 'refresh') void runOp(() => explorer.refresh());
      else if (id === 'copyPath') void runOp(() => copyText(m.copyPathTarget));
      else if (id === 'openTerminal' && m.terminalDir) void runOp(() => openTerminal(m.terminalDir));
      else if (id === 'togglePin' && m.pinTarget) deps.pins.togglePin(m.pinTarget);
      else if (id === 'recycle' && targetPaths.length > 0) void executeDeletePaths(targetPaths, false);
      else if (id === 'deleteForever' && targetPaths.length > 0) pendingPermanentPaths = targetPaths;
      else if (id === 'properties' && m.propertiesTarget) {
        void runOp(() => openProperties(m.propertiesTarget));
      } else if (id === 'moreOptions') openLegacyMenu(m.dir, m.names, m.x, m.y, deps);
    },
  };
}
