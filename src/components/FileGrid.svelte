<script lang="ts">
  import { untrack } from 'svelte';
  import { iconKeyForEntry, type FileEntry } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { RevealRequest } from '../lib/stores/fileActions.svelte';
  import type { IconStore } from '../lib/stores/icons.svelte';
  import type { SelectionStore } from '../lib/stores/selection.svelte';
  import type { ThumbnailStore } from '../lib/stores/thumbnails.svelte';
  import type { ViewStatus } from '../lib/stores/tabs.svelte';
  import { displayEntryName, joinPath } from '../lib/utils/format';
  import { handleFileGridKey, splitRenameSelectionRange } from '../lib/utils/rubberband';
  import { calcGridWindow } from '../lib/utils/virtual';

  interface Props {
    path: string; entries: readonly FileEntry[]; status: ViewStatus; error: string | null;
    thumbSize: 96 | 192; showExtensions?: boolean; revealRequest?: RevealRequest | null;
    icons: IconStore; thumbnails: ThumbnailStore; selection: SelectionStore; i18n: ReturnType<typeof createI18nStore>;
    renamingIndex: number | null; cutPaths?: ReadonlySet<string>; pendingPaths?: ReadonlySet<string>; draggingOver?: boolean;
    onOpenEntry: (entry: FileEntry) => void; onStartRename: (i: number) => void;
    onCommitRename: (e: FileEntry, n: string) => void; onCancelRename: () => void;
    onDeleteRequest: (perm: boolean) => void; onRetry: () => void; onCopy?: () => void;
    onCut?: () => void; onPaste?: () => void; onNewFolder?: () => void;
    onContextMenu?: (names: string[], event: MouseEvent) => void;
  }

  let {
    path, entries, status, error, thumbSize, showExtensions = true, revealRequest = null,
    icons, thumbnails, selection, i18n, renamingIndex, cutPaths, pendingPaths, draggingOver = false,
    onOpenEntry, onStartRename, onCommitRename, onCancelRename, onDeleteRequest, onRetry,
    onCopy, onCut, onPaste, onNewFolder, onContextMenu,
  }: Props = $props();

  let viewportEl: HTMLDivElement | undefined = $state();
  let renameEl: HTMLInputElement | undefined = $state();
  let draft = $state('');
  let scrollTop = $state(0);
  let viewportHeight = $state(520);
  let viewportWidth = $state(860);
  let highlightedIndex = $state(-1);
  let lastRevealSeq = 0;
  let highlightTimer: ReturnType<typeof setTimeout> | undefined;

  function clearHighlight() {
    if (highlightTimer !== undefined) { clearTimeout(highlightTimer); highlightTimer = undefined; }
    highlightedIndex = -1;
  }

  const cellW = $derived(thumbSize === 192 ? 220 : 132);
  const cellH = $derived(thumbSize === 192 ? 236 : 148);
  const win = $derived(calcGridWindow(entries.length, scrollTop, viewportHeight, viewportWidth, cellW, cellH, 2));
  const visibleItems = $derived(entries.slice(win.startIndex, win.endIndex));

  let prevPath = '';
  $effect(() => {
    const p = path;
    if (p !== prevPath) { prevPath = p; scrollTop = 0; untrack(() => { clearHighlight(); if (viewportEl) viewportEl.scrollTop = 0; }); }
  });
  $effect(() => {
    const el = viewportEl; if (!el) return;
    const sync = () => { viewportHeight = el.clientHeight || 520; viewportWidth = el.clientWidth || 860; };
    sync(); const obs = new ResizeObserver(sync); obs.observe(el); return () => obs.disconnect();
  });
  $effect(() => () => clearHighlight());
  $effect(() => {
    const req = revealRequest;
    const el = viewportEl;
    if (!req || req.index < 0 || !el || req.seq === lastRevealSeq) return;
    lastRevealSeq = req.seq;
    untrack(() => {
      scrollGridIntoView(req.index, Boolean(req.center));
      if (req.highlight) {
        clearHighlight();
        highlightedIndex = req.index;
        highlightTimer = setTimeout(() => { highlightedIndex = -1; highlightTimer = undefined; }, 1600);
        el.focus({ preventScroll: true });
      }
    });
  });
  $effect(() => {
    const dir = untrack(() => path);
    icons.requestVisible(visibleItems.map((e) => iconKeyForEntry(dir, e)));
    thumbnails.requestVisible(dir, visibleItems, thumbSize);
  });
  $effect(() => {
    if (renamingIndex === null) return;
    const entry = entries[renamingIndex];
    if (!entry) return;
    draft = entry.name;
    queueMicrotask(() => {
      if (!renameEl) return;
      renameEl.focus();
      const range = splitRenameSelectionRange(entry.name, entry.isDir);
      renameEl.setSelectionRange(range.start, range.end);
    });
  });

  function scrollGridIntoView(idx: number, center = false) {
    if (!viewportEl || idx < 0) return;
    const cols = Math.max(1, win.cols);
    const h = viewportEl.clientHeight || viewportHeight;
    const top = Math.floor(idx / cols) * cellH;
    let nextTop: number | null = null;
    if (center) {
      const totalRows = Math.ceil(entries.length / cols);
      const maxTop = Math.max(0, totalRows * cellH - h);
      nextTop = Math.max(0, Math.min(maxTop, Math.round(top - (h - cellH) / 2)));
    } else if (top < viewportEl.scrollTop) {
      nextTop = top;
    } else if (top + cellH > viewportEl.scrollTop + h) {
      nextTop = top + cellH - h;
    }
    if (nextTop !== null) { viewportEl.scrollTop = nextTop; scrollTop = nextTop; }
  }

  function handleItemContextMenu(i: number, ev: MouseEvent) {
    ev.preventDefault(); ev.stopPropagation();
    if (!selection.isSelected(i)) selection.click(i, { ctrl: false, shift: false }, entries.length);
    onContextMenu?.(selection.selectedIndices.map((idx) => entries[idx]?.name).filter((n): n is string => Boolean(n)), ev);
  }
</script>

<section class="grid-pane" aria-label={i18n.t('fileListAria')}>
  {#if status === 'loading' && entries.length === 0}
    <div class="center-state" aria-busy="true"><div class="skeleton-line"></div></div>
  {:else if status === 'error'}
    <div class="center-state" role="alert"><p class="err-msg">{error}</p><button type="button" class="btn-primary" onclick={onRetry}>{i18n.t('retry')}</button></div>
  {:else if entries.length === 0}
    <div class="center-state" role="region" tabindex="-1" oncontextmenu={(e) => { e.preventDefault(); onContextMenu?.([], e); }}><p class="empty-msg">{i18n.t('emptyFolder')}</p></div>
  {:else}
    <div class="grid-viewport" role="listbox" tabindex="0" aria-multiselectable="true" aria-label={i18n.t('fileListBoxAria')}
      bind:this={viewportEl} onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
      oncontextmenu={(e) => { e.preventDefault(); selection.clear(); onContextMenu?.([], e); }}
      onkeydown={(e) => renamingIndex === null && handleFileGridKey(e, win.cols, { entries, selection, pageSize: win.cols, onScrollTo: scrollGridIntoView, onOpenEntry, onStartRename, onDeleteRequest, onCopy, onCut, onPaste, onNewFolder })}>
      <div class="grid-spacer" style="height: {win.totalHeight}px">
        <div class="grid-window" style="transform: translateY({win.offsetY}px); grid-template-columns: repeat({win.cols}, minmax(0, 1fr));">
          {#each visibleItems as entry, i (win.startIndex + i)}
            {@const idx = win.startIndex + i}
            {@const full = joinPath(path, entry.name)}
            {@const thumb = entry.isDir ? undefined : thumbnails.get(full, thumbSize, entry.modified, entry.size)}
            {@const icon = icons.getIcon(iconKeyForEntry(path, entry))}
            <div role="option" tabindex={selection.focusedIndex === idx ? 0 : -1} aria-selected={selection.isSelected(idx)}
              class="grid-card" class:selected={selection.isSelected(idx)} class:highlighted={highlightedIndex === idx} class:cut-item={Boolean(cutPaths?.has(full.toLowerCase()))}
              class:pending-op={Boolean(pendingPaths?.has(full.toLowerCase()))} class:hidden-item={(entry.attrs & 0x2) !== 0} style="height: {cellH - 8}px"
              onpointerdown={(e) => e.button === 0 && renamingIndex === null && selection.click(idx, { ctrl: e.ctrlKey || e.metaKey, shift: e.shiftKey }, entries.length)}
              ondblclick={() => renamingIndex === null && onOpenEntry(entry)} oncontextmenu={(e) => handleItemContextMenu(idx, e)}>
              <div class="grid-thumb" style="width: {thumbSize}px; height: {thumbSize}px">
                {#if thumb}<img src={thumb} alt="" class="thumb-img" decoding="async" />
                {:else if icon}<img src={icon} alt="" class="thumb-fallback" decoding="async" />
                {:else}<span class="icon-placeholder" class:folder={entry.isDir}></span>{/if}
              </div>
              {#if renamingIndex === idx}
                <form class="rename-form" onsubmit={(e) => { e.preventDefault(); const t = draft.trim(); if (!t || t === entry.name) onCancelRename(); else onCommitRename(entry, t); }}>
                  <input bind:this={renameEl} bind:value={draft} class="rename-input" type="text" aria-label={i18n.t('renameAria', { name: entry.name })}
                    onkeydown={(e) => { e.stopPropagation(); if (e.key === 'Escape') { e.preventDefault(); onCancelRename(); } }}
                    onblur={onCancelRename} onpointerdown={(e) => e.stopPropagation()} />
                </form>
              {:else}<span class="grid-label" title={entry.name}>{displayEntryName(entry, showExtensions)}</span>{/if}
            </div>
          {/each}
        </div>
      </div>
    </div>
  {/if}
  {#if draggingOver && path}<div class="drop-overlay" aria-hidden="true"><span>{i18n.t('dropToCopy', { path })}</span></div>{/if}
</section>

<style>
  .grid-pane { position: relative; flex: 1; display: flex; flex-direction: column; min-height: 0; background: var(--bg-app); }
  .grid-viewport { flex: 1; overflow-y: auto; outline: none; padding: 8px; }
  .grid-spacer { position: relative; width: 100%; }
  .grid-window { position: absolute; left: 0; right: 0; top: 0; display: grid; gap: 8px; }
  .grid-card { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 6px; padding: 6px; border: 1px solid transparent; border-radius: 9px; cursor: default; user-select: none; transition: background var(--dur-fast) var(--ease-orca), border-color var(--dur-fast) var(--ease-orca); }
  .grid-card:hover { background: var(--bg-hover); }
  .grid-card.selected { background: var(--accent-tint); border-color: var(--accent-border); }
  .grid-card.highlighted { border-color: var(--accent); animation: grid-reveal-pulse 1.5s var(--ease-orca); }
  @keyframes grid-reveal-pulse { 0%, 40% { background: color-mix(in srgb, var(--accent) 32%, transparent); } 100% { background: var(--accent-tint); } }
  @media (prefers-reduced-motion: reduce) { .grid-card.highlighted { animation: none; background: color-mix(in srgb, var(--accent) 26%, transparent); } }
  .grid-card.cut-item, .grid-card.hidden-item { opacity: 0.56; } .grid-card.pending-op { opacity: 0.34; pointer-events: none; }
  .grid-thumb { display: grid; place-items: center; overflow: hidden; border-radius: 7px; background: var(--bg-panel); }
  .thumb-img { width: 100%; height: 100%; object-fit: cover; display: block; } .thumb-fallback { width: 36px; height: 36px; object-fit: contain; }
  .icon-placeholder { width: 32px; height: 32px; border-radius: 6px; background: var(--border-strong); } .icon-placeholder.folder { background: var(--folder-color); }
  .grid-label { width: 100%; text-align: center; font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rename-form, .rename-input { width: 100%; font: inherit; font-size: 12px; text-align: center; } .rename-input { padding: 2px 5px; border: 1px solid var(--accent); border-radius: 4px; background: var(--bg-app); color: var(--text-primary); }
  .center-state { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; color: var(--text-secondary); } .skeleton-line { width: min(260px, 60%); height: 14px; border-radius: 7px; background: var(--bg-surface); }
  .drop-overlay { position: absolute; inset: 8px; display: flex; align-items: center; justify-content: center; background: var(--accent-tint); border: 2px dashed var(--accent); border-radius: 12px; pointer-events: none; font-weight: 600; }
</style>
