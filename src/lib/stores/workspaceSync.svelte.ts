import { untrack } from 'svelte';
import { createAutoResort, SIZE_SORT_KEYS } from './autoSort';
import { syncWatchedPath } from './fileActions.svelte';
import type { SelectionStore } from './selection.svelte';
import type { SettingsStore } from './settings.svelte';
import type { SizeStore } from './sizes.svelte';
import type { TabManager } from './tabManager.svelte';
import type { ExplorerStore } from './tabs.svelte';

export interface WorkspaceEffectsDeps {
  explorer: ExplorerStore;
  sizes: SizeStore;
  selection: SelectionStore;
  settings: SettingsStore;
  tabManager: TabManager;
  autoResort: ReturnType<typeof createAutoResort>;
  getRenamingIndex: () => number | null;
  cancelRename: () => void;
}

/** Binds reactive workspace side-effects (watch sync, size auto-scan, resort, visibility, tab sync). */
export function bindWorkspaceEffects(deps: WorkspaceEffectsDeps): void {
  const { explorer, sizes, selection, settings, tabManager, autoResort } = deps;
  let loadSeq = 0;
  let prevStatus = '';
  let lastScannedKey = '';

  $effect(() => {
    const p = explorer.path;
    syncWatchedPath(p);
    untrack(() => {
      loadSeq += 1;
      if (!p) lastScannedKey = '';
      autoResort.cancel();
      selection.clear();
      deps.cancelRename();
      sizes.clear();
    });
  });

  $effect(() => {
    const [st, p] = [explorer.status, explorer.path];
    untrack(() => {
      if (st === 'loading' && prevStatus !== 'loading') { loadSeq += 1; sizes.clear(); }
      prevStatus = st;
      if (st === 'ready' && p) {
        const key = `${loadSeq}:${p}`;
        if (key !== lastScannedKey) { lastScannedKey = key; sizes.scheduleStart(p, 120); }
      }
    });
  });

  $effect(() => {
    const [revision, done, scanning, status, sortKey] = [
      sizes.revision, sizes.done, sizes.scanning, explorer.status, explorer.sortKey,
    ];
    untrack(() => autoResort.sync({
      revision, done, scanning, status, sortKey,
      renaming: deps.getRenamingIndex() !== null, hasSelection: selection.count > 0,
      canLiveResort: () =>
        deps.getRenamingIndex() === null && selection.count === 0 &&
        explorer.status === 'ready' && SIZE_SORT_KEYS.has(explorer.sortKey),
      getSnapshot: () => sizes.snapshot(), onResort: (snap) => explorer.resort(snap),
    }));
  });

  $effect(() => {
    const show = settings.showHidden;
    untrack(() => explorer.setShowHidden(show, sizes.snapshot()));
  });

  $effect(() => {
    void explorer.path; void explorer.sortKey; void explorer.sortDir;
    untrack(() => tabManager.syncFromExplorer());
  });
}
