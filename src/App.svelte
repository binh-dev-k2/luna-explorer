<script lang="ts">
  import { onMount, type Component } from 'svelte';
  import { listDrives, openPath, takeInitialOpenPath, type DriveInfo, type FileEntry } from './lib/api';
  import { showMainWindow } from './lib/apiOps';
  import { createI18nStore } from './lib/i18n/index.svelte';
  import { createAutoResort } from './lib/stores/autoSort';
  import { createColumnsStore } from './lib/stores/columns.svelte';
  import { createFileActions } from './lib/stores/fileActions.svelte';
  import { createFileOpsStore } from './lib/stores/fileOps.svelte';
  import FileOpToast from './components/FileOpToast.svelte';
  import DrivesHomeView from './components/DrivesHomeView.svelte';
  import { createIconStore } from './lib/stores/icons.svelte';
  import { createPinsStore } from './lib/stores/pins.svelte';
  import { createSearchStore } from './lib/stores/search.svelte';
  import { createSelectionStore } from './lib/stores/selection.svelte';
  import { createSettingsStore } from './lib/stores/settings.svelte';
  import { createSizeStore } from './lib/stores/sizes.svelte';
  import { createTabManager, HOME_TAB_PATH } from './lib/stores/tabManager.svelte';
  import { createExplorerStore } from './lib/stores/tabs.svelte';
  import { createThemeStore } from './lib/stores/theme.svelte';
  import { createThumbnailStore } from './lib/stores/thumbnails.svelte';
  import { bindWorkspaceEffects, bindWorkspaceListeners } from './lib/stores/workspaceSync.svelte';
  import { handleExplorerShortcut } from './lib/utils/rubberband';
  import AddressBar from './components/AddressBar.svelte';
  import ConfirmDialog from './components/ConfirmDialog.svelte';
  import ContextMenu from './components/ContextMenu.svelte';
  import CreateItemDialog from './components/CreateItemDialog.svelte';
  import DefaultExplorerBanner from './components/DefaultExplorerBanner.svelte';
  import FileGrid from './components/FileGrid.svelte';
  import FileList from './components/FileList.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import TabBar from './components/TabBar.svelte';
  import TitleBar from './components/TitleBar.svelte';

  const i18n = createI18nStore(); const theme = createThemeStore(); const explorer = createExplorerStore();
  const settings = createSettingsStore();
  const tabManager = createTabManager(explorer, i18n.t('homeTab'));
  const sizes = createSizeStore(); const icons = createIconStore(); const thumbnails = createThumbnailStore();
  const selection = createSelectionStore(); const pins = createPinsStore(); const search = createSearchStore();
  const columns = createColumnsStore(); const autoResort = createAutoResort(200); const fileOps = createFileOpsStore();

  let drives = $state<DriveInfo[]>([]);
  let drivesLoading = $state(true);
  let rawDrivesError = $state<unknown>(null);
  let rawOpError = $state<unknown>(null);
  let addressBar: AddressBar | undefined = $state();
  let PreviewPaneComp = $state.raw<Component<any> | null>(null);
  let SearchPanelComp = $state.raw<Component<any> | null>(null);

  async function runOp(task: () => Promise<void>) { rawOpError = null; try { await task(); } catch (err) { rawOpError = err; } }
  const actions = createFileActions({ explorer, selection, sizes, fileOps, runOp });

  const drivesError = $derived(rawDrivesError !== null ? i18n.tError(rawDrivesError) : null);
  const quickError = $derived(pins.quickError !== null ? i18n.tError(pins.quickError) : null);
  const opError = $derived(rawOpError !== null ? i18n.tError(rawOpError) : null);
  const listError = $derived(explorer.error ? i18n.tError(explorer.error) : null);
  const previewEntry = $derived(
    selection.selectedIndices.length === 1 ? (explorer.entries[selection.selectedIndices[0]] ?? null)
      : selection.focusedIndex >= 0 ? (explorer.entries[selection.focusedIndex] ?? null) : null,
  );
  const viewProps = $derived({
    path: explorer.path, entries: explorer.entries, status: explorer.status, error: listError, icons, selection, i18n,
    renamingIndex: actions.renamingIndex, showExtensions: settings.showExtensions, revealRequest: actions.revealRequest,
    cutPaths: actions.cutPaths, pendingPaths: fileOps.pendingPaths, draggingOver: actions.draggingOver,
    onOpenEntry: (e: FileEntry) => actions.openEntry(e), onStartRename: (i: number) => actions.startRename(i),
    onCommitRename: (e: FileEntry, n: string) => actions.commitRename(e, n), onCancelRename: () => actions.cancelRename(),
    onDeleteRequest: (p: boolean) => actions.requestDelete(p), onRetry: () => explorer.refresh(),
    onCopy: () => actions.copySelected(), onCut: () => actions.cutSelected(), onPaste: () => actions.pasteIntoCurrent(),
    onNewFolder: () => actions.openNewFolder(),
    onContextMenu: (names: string[], ev: MouseEvent) => actions.openContextMenu(names, ev, { pins, i18n, onOpenInNewTab: (t) => tabManager.openTab(t) }),
  });

  bindWorkspaceEffects({
    explorer, sizes, selection, settings, tabManager, autoResort,
    getRenamingIndex: () => actions.renamingIndex, cancelRename: () => actions.cancelRename(),
  });
  $effect(() => { if (settings.previewOpen && !PreviewPaneComp) void import('./components/PreviewPane.svelte').then((m) => (PreviewPaneComp = m.default)); });
  $effect(() => { if (search.open && !SearchPanelComp) void import('./components/SearchPanel.svelte').then((m) => (SearchPanelComp = m.default)); });

  async function loadDrives(navigateInitial: boolean) {
    drivesLoading = true; rawDrivesError = null;
    try {
      drives = await listDrives();
      if (navigateInitial && drives.length > 0 && !explorer.path) {
        await explorer.navigate(`${(drives.find((d) => d.letter === 'C:') ?? drives[0]).letter}\\`);
      }
    } catch (err) { rawDrivesError = err; } finally { drivesLoading = false; }
  }

  onMount(() => {
    void settings.load(); void pins.loadQuickAccess();
    requestAnimationFrame(() => requestAnimationFrame(() => { void showMainWindow(theme.mode).catch(() => {}); }));
    void Promise.all([tabManager.initFromSession(), takeInitialOpenPath().catch(() => null)]).then(([restored, initDir]) => {
      if (initDir && (initDir !== HOME_TAB_PATH || restored)) void (restored || initDir === HOME_TAB_PATH ? tabManager.openTab(initDir) : explorer.navigate(initDir));
      return loadDrives(!restored && !initDir);
    });
    return bindWorkspaceListeners({
      explorer, sizes, onDragging: (over) => actions.setDraggingOver(over), onDropFiles: (paths) => actions.dropFilesIntoCurrent(paths),
      onOpenFolderTab: (dir) => void tabManager.openTab(dir), onFileOpProgress: (ev) => fileOps.applyProgress(ev),
      onDispose: () => { autoResort.cancel(); icons.dispose(); thumbnails.dispose(); settings.dispose(); tabManager.dispose(); search.dispose(); fileOps.dispose(); },
    });
  });
</script>

<svelte:window onkeydown={(e) => actions.pendingPermanentPaths.length === 0 && !actions.createDialogMode && !search.open && actions.renamingIndex === null && handleExplorerShortcut(e, {
  focusAddress: () => addressBar?.focusEdit(), goBack: () => void explorer.goBack(), goForward: () => void explorer.goForward(), goUp: () => void explorer.goUp(),
  toggleSidebar: () => pins.toggleSidebar(), onPaste: () => actions.pasteIntoCurrent(), onNewFile: () => actions.openNewFile(), onNewFolder: () => actions.openNewFolder(),
  onNewTab: () => tabManager.openTab(), onCloseTab: () => tabManager.closeTab(tabManager.activeTabId),
  onNextTab: () => tabManager.nextTab(), onPrevTab: () => tabManager.prevTab(), onTogglePreview: () => settings.togglePreview(),
  onToggleSearch: () => search.togglePanel(explorer.path),
})} />

<div class="app-shell">
  <TitleBar currentPath={explorer.path} {i18n} {theme} />
  <TabBar tabs={tabManager.tabs} activeTabId={tabManager.activeTabId} quickAccess={pins.quickAccess} {i18n}
    onSelect={(id) => tabManager.selectTab(id)} onClose={(id) => tabManager.closeTab(id)} onNewTab={() => tabManager.openTab()} onReorder={(fromId, toIdx) => tabManager.moveTab(fromId, toIdx)} />
  <AddressBar bind:this={addressBar} path={explorer.path} {i18n} loading={explorer.status === 'loading' || explorer.refreshing}
    {columns} {settings} viewMode={settings.viewMode} previewOpen={settings.previewOpen}
    canGoBack={explorer.canGoBack} canGoForward={explorer.canGoForward} canGoUp={explorer.canGoUp}
    onBack={() => explorer.goBack()} onForward={() => explorer.goForward()} onUp={() => explorer.goUp()} onRefresh={() => explorer.refresh()}
    onNavigate={(t) => explorer.navigate(t)} onToggleSearch={() => search.togglePanel(explorer.path)} onNewFile={() => actions.openNewFile()} onNewFolder={() => actions.openNewFolder()}
    onCycleViewMode={() => settings.cycleViewMode()} onTogglePreview={() => settings.togglePreview()} />
  <div class="workspace" class:sidebar-closed={!pins.sidebarOpen} class:preview-open={settings.previewOpen}>
    {#if pins.sidebarOpen}<button type="button" class="sidebar-scrim" aria-label={i18n.t('toggleSidebar')} onclick={() => pins.setSidebarOpen(false)}></button>{/if}
    <Sidebar {drives} {drivesLoading} {drivesError} quickAccess={pins.quickAccess} quickLoading={pins.quickLoading} {quickError}
      pinned={pins.pinned} currentPath={explorer.path} open={pins.sidebarOpen} {i18n}
      onSelectPath={(t) => explorer.navigate(t)} onToggleSidebar={() => pins.toggleSidebar()} onUnpin={(p) => pins.unpin(p)}
      onRetryDrives={() => loadDrives(explorer.path === '')} onRetryQuick={() => pins.loadQuickAccess()} />
    <main class="main-pane">
      <h1 class="visually-hidden">{i18n.t('appTitle')}</h1>
      {#if opError}<div class="op-error-banner" role="alert"><span>{opError}</span><button type="button" class="banner-close" aria-label={i18n.t('closeNotice')} onclick={() => (rawOpError = null)}>✕</button></div>{/if}
      <DefaultExplorerBanner {settings} {i18n} />
      {#if !explorer.path}<DrivesHomeView {drives} loading={drivesLoading} error={drivesError} {i18n} onOpenDrive={(letter) => void explorer.navigate(`${letter}\\`)} onRetry={() => void loadDrives(false)} />
      {:else if settings.viewMode === 'details'}
        <FileList {...viewProps} sortKey={explorer.sortKey} sortDir={explorer.sortDir} {columns} {sizes} onSort={(k) => explorer.setSort(k, sizes.snapshot())} onOpenColumnPicker={() => addressBar?.toggleColumnPicker()} />
      {:else}<FileGrid {...viewProps} thumbSize={settings.viewMode === 'grid192' ? 192 : 96} {thumbnails} />{/if}
    </main>
    {#if settings.previewOpen && PreviewPaneComp}<PreviewPaneComp path={explorer.path} entry={previewEntry} {i18n} onOpenExternal={(e: FileEntry) => actions.openEntry(e)} />{/if}
  </div>
  <footer class="status-bar">
    <span class="status-main">{i18n.t('summaryItems', { count: explorer.loadedCount })}{selection.count > 0 ? ` · ${i18n.t('summarySelected', { count: selection.count })}` : ''}{sizes.scanning ? ` · ${i18n.t('scanning')}` : ''}</span>
    <span class="status-timing">{explorer.totalLoadMs !== null ? i18n.t('summaryDoneIn', { ms: explorer.totalLoadMs }) : explorer.firstBatchMs !== null ? i18n.t('summaryFirstFrame', { ms: explorer.firstBatchMs }) : ''}</span>
  </footer>
  <ConfirmDialog open={actions.pendingPermanentPaths.length > 0} title={i18n.t('confirmDeleteTitle')} message={i18n.t('confirmDeleteMessage', { count: actions.pendingPermanentPaths.length })} cancelText={i18n.t('cancel')} confirmText={i18n.t('deleteForever')} onConfirm={() => actions.executeDelete(actions.pendingPermanentPaths, true)} onCancel={() => actions.cancelDelete()} />
  <CreateItemDialog mode={actions.createDialogMode} existingNames={explorer.entries.map((e) => e.name)} {i18n} onConfirm={(n) => actions.createItem(n)} onCancel={() => actions.cancelCreate()} />
  {#if SearchPanelComp}<SearchPanelComp {search} currentPath={explorer.path} {i18n} onOpenHit={(h: { isDir: boolean; path: string }) => (h.isDir ? void explorer.navigate(h.path) : void runOp(() => openPath(h.path)))} onRevealDir={(d: string) => void explorer.navigate(d)} />{/if}
  <FileOpToast tasks={fileOps.tasks} {i18n} onCancel={(id) => fileOps.requestCancel(id)} onDismiss={(id) => fileOps.dismiss(id)} />
  <ContextMenu menu={actions.contextMenu} shellItems={actions.shellItems} shellLoading={actions.shellLoading} shellError={actions.shellError} {i18n} onAction={(id) => actions.runContextAction(id, { pins, i18n, onOpenInNewTab: (t) => tabManager.openTab(t) })} onRequestShellAddons={() => actions.requestShellAddons()} onShellAction={(id) => actions.runShellAction(id)} onClose={() => actions.closeContextMenu()} />
</div>
