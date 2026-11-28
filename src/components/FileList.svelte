<script lang="ts">
  import { untrack } from 'svelte';
  import { iconKeyForEntry, type FileEntry, type SortDirection, type SortKey } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { ColumnsStore } from '../lib/stores/columns.svelte';
  import type { RevealRequest } from '../lib/stores/fileActions.svelte';
  import type { IconStore } from '../lib/stores/icons.svelte';
  import type { SelectionStore } from '../lib/stores/selection.svelte';
  import type { createSizeStore } from '../lib/stores/sizes.svelte';
  import type { ViewStatus } from '../lib/stores/tabs.svelte';
  import { joinPath } from '../lib/utils/format';
  import { createRubberBandController, handleFileListKey, type RubberBandRect } from '../lib/utils/rubberband';
  import { calcVirtualWindow, ROW_HEIGHT } from '../lib/utils/virtual';
  import FileRow from './FileRow.svelte';
  import SummaryBar from './SummaryBar.svelte';

  type I18nStore = ReturnType<typeof createI18nStore>;
  type SizeStore = ReturnType<typeof createSizeStore>;

  interface Props {
    path: string; entries: readonly FileEntry[]; status: ViewStatus; error: string | null;
    sortKey: SortKey; sortDir: SortDirection; columns: ColumnsStore; icons: IconStore; selection: SelectionStore;
    sizes: SizeStore; i18n: I18nStore; renamingIndex: number | null; showExtensions?: boolean;
    revealRequest?: RevealRequest | null; cutPaths?: ReadonlySet<string>; pendingPaths?: ReadonlySet<string>; draggingOver?: boolean;
    onSort: (key: SortKey) => void; onOpenEntry: (entry: FileEntry) => void;
    onStartRename: (index: number) => void; onCommitRename: (entry: FileEntry, newName: string) => void;
    onCancelRename: () => void; onDeleteRequest: (permanent: boolean) => void; onRetry: () => void;
    onCopy?: () => void; onCut?: () => void; onPaste?: () => void; onNewFolder?: () => void;
    onOpenColumnPicker?: () => void; onContextMenu?: (names: string[], event: MouseEvent) => void;
  }

  let {
    path, entries, status, error, sortKey, sortDir, columns, icons, selection, sizes, i18n, renamingIndex,
    showExtensions = true, revealRequest = null, cutPaths, pendingPaths, draggingOver = false, onSort, onOpenEntry, onStartRename, onCommitRename,
    onCancelRename, onDeleteRequest, onRetry, onCopy, onCut, onPaste, onNewFolder, onOpenColumnPicker, onContextMenu,
  }: Props = $props();

  let listPaneEl: HTMLElement | undefined = $state();
  let viewportEl: HTMLDivElement | undefined = $state();
  let paneWidth = $state(960);
  let scrollTop = $state(0);
  let viewportHeight = $state(520);
  let sortStatusText = $state('');
  let rubberBand = $state<RubberBandRect | null>(null);
  let highlightedIndex = $state(-1);
  let lastRevealSeq = 0;
  let highlightTimer: ReturnType<typeof setTimeout> | undefined;

  function clearHighlight() {
    if (highlightTimer !== undefined) { clearTimeout(highlightTimer); highlightTimer = undefined; }
    highlightedIndex = -1;
  }

  const band = createRubberBandController({
    rowHeight: ROW_HEIGHT, canStart: () => renamingIndex === null, getViewport: () => viewportEl,
    getCount: () => entries.length, getSelection: () => selection, onRect: (r) => (rubberBand = r),
  });
  const layout = $derived(columns.computeLayout(paneWidth));
  const win = $derived(calcVirtualWindow(entries.length, scrollTop, viewportHeight, ROW_HEIGHT, 8));
  const visibleRows = $derived(entries.slice(win.startIndex, win.endIndex));

  let prevPath = '';
  $effect(() => {
    const p = path;
    if (p !== prevPath) { prevPath = p; scrollTop = 0; untrack(() => { clearHighlight(); if (viewportEl) viewportEl.scrollTop = 0; }); }
  });
  $effect(() => {
    const pane = listPaneEl; if (!pane) return;
    const sync = () => (paneWidth = pane.clientWidth || 960);
    sync(); const obs = new ResizeObserver(sync); obs.observe(pane); return () => obs.disconnect();
  });
  $effect(() => {
    const el = viewportEl; if (!el) return;
    const sync = () => (viewportHeight = el.clientHeight || 520);
    sync(); const obs = new ResizeObserver(sync); obs.observe(el); return () => obs.disconnect();
  });
  $effect(() => () => clearHighlight());
  $effect(() => {
    const req = revealRequest;
    const el = viewportEl;
    if (!req || req.index < 0 || !el || req.seq === lastRevealSeq) return;
    lastRevealSeq = req.seq;
    untrack(() => {
      scrollIntoViewIfNeeded(req.index, Boolean(req.center));
      if (req.highlight) {
        clearHighlight();
        highlightedIndex = req.index;
        highlightTimer = setTimeout(() => { highlightedIndex = -1; highlightTimer = undefined; }, 1600);
        el.focus({ preventScroll: true });
      }
    });
  });
  $effect(() => { icons.requestVisible(visibleRows.map((e) => iconKeyForEntry(untrack(() => path), e))); });

  function scrollIntoViewIfNeeded(idx: number, center = false) {
    if (!viewportEl || idx < 0) return;
    const h = viewportEl.clientHeight || viewportHeight;
    const top = idx * ROW_HEIGHT;
    const bottom = top + ROW_HEIGHT;
    let nextTop: number | null = null;
    if (center) {
      const maxTop = Math.max(0, entries.length * ROW_HEIGHT - h);
      nextTop = Math.max(0, Math.min(maxTop, Math.round(top - (h - ROW_HEIGHT) / 2)));
    } else if (top < viewportEl.scrollTop) {
      nextTop = top;
    } else if (bottom > viewportEl.scrollTop + h) {
      nextTop = bottom - h;
    }
    if (nextTop !== null) { viewportEl.scrollTop = nextTop; scrollTop = nextTop; }
  }

  function handleRowContextMenu(i: number, ev: MouseEvent) {
    ev.preventDefault(); ev.stopPropagation();
    if (!selection.isSelected(i)) selection.click(i, { ctrl: false, shift: false }, entries.length);
    onContextMenu?.(selection.selectedIndices.map((idx) => entries[idx]?.name).filter((n): n is string => Boolean(n)), ev);
  }
</script>

<section bind:this={listPaneEl} class="list-pane" style="--table-cols: {layout.gridTemplate}" aria-label={i18n.t('fileListAria')}>
  <p class="visually-hidden" role="status">{sortStatusText}</p>
  <SummaryBar {path} totalSize={sizes.totalSize} totalAllocated={sizes.totalAllocated} totalFiles={sizes.totalFiles} totalFolders={sizes.totalFolders} visibleCols={layout.visibleSet} {i18n} />
  <div class="col-header" role="row" tabindex="-1" oncontextmenu={(e) => { e.preventDefault(); onOpenColumnPicker?.(); }}>
    {#each layout.visibleKeys as key (key)}
      {@const def = columns.byKey[key]}
      <div class="col-head-cell col-{key}">
        {#if key !== 'name'}
          <span class="col-resizer" class:active={columns.drag.activeKey === key} role="separator" aria-orientation="vertical"
            aria-label={i18n.t('columnResizeAria', { column: i18n.t(def.labelKey) })}
            onpointerdown={(e) => columns.drag.onPointerDown(key, e)} onpointermove={(e) => columns.drag.onPointerMove(e)}
            onpointerup={() => columns.drag.onPointerUp()} onpointercancel={() => columns.drag.onPointerUp()}
            ondblclick={(e) => { e.stopPropagation(); columns.resetWidth(key); }}></span>
        {/if}
        <button type="button" class="col-btn" class:col-right={def.right} class:active={sortKey === key} title={i18n.t(def.labelKey)}
          onclick={() => { onSort(key); sortStatusText = i18n.t('sortedStatus', { count: entries.length, column: i18n.t(def.labelKey) }); }}>
          {i18n.t(def.labelKey)}{sortKey === key ? (sortDir === 'asc' ? ' ▲' : ' ▼') : ''}
        </button>
      </div>
    {/each}
  </div>

  {#if status === 'loading' && entries.length === 0}
    <div class="center-state" aria-busy="true"><div class="skeleton-line"></div><div class="skeleton-line"></div></div>
  {:else if status === 'error'}
    <div class="center-state" role="alert"><p class="err-msg">{error}</p><button type="button" class="btn-primary" onclick={onRetry}>{i18n.t('retry')}</button></div>
  {:else if entries.length === 0}
    <div class="center-state" role="region" tabindex="-1" aria-label={i18n.t('emptyFolder')} oncontextmenu={(e) => { e.preventDefault(); onContextMenu?.([], e); }}><p class="empty-msg">{i18n.t('emptyFolder')}</p></div>
  {:else}
    <div class="viewport" role="listbox" tabindex="0" aria-multiselectable="true" aria-label={i18n.t('fileListBoxAria')}
      bind:this={viewportEl} onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
      oncontextmenu={(e) => { e.preventDefault(); selection.clear(); onContextMenu?.([], e); }}
      onpointerdown={band.onPointerDown} onpointermove={band.onPointerMove} onpointerup={band.onPointerUp} onpointercancel={band.onPointerUp}
      onkeydown={(e) => renamingIndex === null && handleFileListKey(e, {
        entries, selection, pageSize: Math.max(1, Math.floor(viewportHeight / ROW_HEIGHT) - 1),
        onScrollTo: scrollIntoViewIfNeeded, onOpenEntry, onStartRename, onDeleteRequest, onCopy, onCut, onPaste, onNewFolder,
      })}>
      <div class="spacer" style="height: {win.totalHeight}px">
        {#if rubberBand}
          <div class="rubber-band" style="transform: translate({rubberBand.left}px, {rubberBand.top}px); width: {rubberBand.width}px; height: {rubberBand.height}px"></div>
        {/if}
        <div class="window" style="transform: translateY({win.offsetY}px)">
          {#each visibleRows as entry, idx (win.startIndex + idx)}
            {@const rowIndex = win.startIndex + idx}
            {@const fullLower = joinPath(path, entry.name).toLowerCase()}
            <FileRow
              {entry} index={rowIndex} iconUrl={icons.getIcon(iconKeyForEntry(path, entry))} {showExtensions}
              sizeInfo={sizes.get(entry.name)} percent={sizes.percentOf(entry.name, entry.size, entry.isDir)} visibleCols={layout.visibleSet} {i18n}
              selected={selection.isSelected(rowIndex)} focused={selection.focusedIndex === rowIndex} highlighted={highlightedIndex === rowIndex}
              renaming={renamingIndex === rowIndex} cut={Boolean(cutPaths?.has(fullLower))} pending={Boolean(pendingPaths?.has(fullLower))}
              onPointerDownRow={(i, ev) => ev.button === 0 && renamingIndex === null && selection.click(i, { ctrl: ev.ctrlKey || ev.metaKey, shift: ev.shiftKey }, entries.length)}
              onDblClickRow={onOpenEntry} onContextMenuRow={handleRowContextMenu} {onCommitRename} {onCancelRename}
            />
          {/each}
        </div>
      </div>
    </div>
  {/if}
  {#if draggingOver && path}
    <div class="drop-overlay" aria-hidden="true"><span>{i18n.t('dropToCopy', { path })}</span></div>
  {/if}
</section>
