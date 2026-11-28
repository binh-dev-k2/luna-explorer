<script lang="ts">
  import type { DirSizeItem, FileEntry } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { ColumnKey } from '../lib/stores/columns.svelte';
  import { displayEntryName, formatBytesAlways, formatCount, formatDate, formatPercent, formatSize } from '../lib/utils/format';
  import { splitRenameSelectionRange } from '../lib/utils/rubberband';

  type I18nStore = ReturnType<typeof createI18nStore>;

  interface Props {
    entry: FileEntry;
    index: number;
    iconUrl: string | undefined;
    sizeInfo: DirSizeItem | undefined;
    percent: number;
    visibleCols: ReadonlySet<ColumnKey>;
    i18n: I18nStore;
    selected: boolean;
    focused: boolean;
    highlighted?: boolean;
    renaming: boolean;
    cut?: boolean;
    pending?: boolean;
    showExtensions?: boolean;
    onPointerDownRow: (index: number, event: PointerEvent) => void;
    onDblClickRow: (entry: FileEntry) => void;
    onContextMenuRow?: (index: number, event: MouseEvent) => void;
    onCommitRename: (entry: FileEntry, newName: string) => void;
    onCancelRename: () => void;
  }

  const FILE_ATTRIBUTE_HIDDEN = 0x2;

  let {
    entry, index, iconUrl, sizeInfo, percent, visibleCols, i18n, selected, focused, highlighted = false, renaming, cut = false, pending = false, showExtensions = true,
    onPointerDownRow, onDblClickRow, onContextMenuRow, onCommitRename, onCancelRename,
  }: Props = $props();

  let draft = $state('');
  let inputEl: HTMLInputElement | undefined = $state();
  const locale = $derived(i18n.intlLocale);
  const clampedPct = $derived(Math.max(0, Math.min(100, percent)));
  const scaleRatio = $derived(clampedPct / 100);
  const formattedModified = $derived(formatDate(entry.modified, locale));
  const pendingDir = $derived(
    entry.isDir && (!sizeInfo || (sizeInfo.scanning && sizeInfo.size === 0 && sizeInfo.files === 0 && sizeInfo.folders === 0)),
  );

  $effect(() => {
    if (!renaming) return;
    draft = entry.name;
    queueMicrotask(() => {
      if (!inputEl) return;
      inputEl.focus();
      const range = splitRenameSelectionRange(entry.name, entry.isDir);
      inputEl.setSelectionRange(range.start, range.end);
    });
  });

  function submitRename(event: SubmitEvent) {
    event.preventDefault();
    const trimmed = draft.trim();
    if (!trimmed || trimmed === entry.name) {
      onCancelRename();
      return;
    }
    onCommitRename(entry, trimmed);
  }

  function onRenameKeydown(event: KeyboardEvent) {
    event.stopPropagation();
    if (event.key === 'Escape') {
      event.preventDefault();
      onCancelRename();
    }
  }
</script>

<div
  role="option"
  tabindex={focused ? 0 : -1}
  aria-selected={selected}
  class="file-row"
  class:selected
  class:focused
  class:highlighted
  class:cut-item={cut}
  class:pending-op={pending}
  class:hidden-item={(entry.attrs & FILE_ATTRIBUTE_HIDDEN) !== 0}
  onpointerdown={(e) => onPointerDownRow(index, e)}
  ondblclick={() => !renaming && onDblClickRow(entry)}
  oncontextmenu={(e) => onContextMenuRow?.(index, e)}
>
  <span class="cell-name col-name">
    <span class="name-bar" aria-hidden="true" style="transform: scaleX({scaleRatio})"></span>
    <span class="icon-slot" aria-hidden="true">
      {#if iconUrl}
        <img class="item-icon" src={iconUrl} alt="" width="16" height="16" decoding="async" />
      {:else}
        <span class="icon-placeholder" class:folder={entry.isDir}></span>
      {/if}
    </span>
    {#if renaming}
      <form class="rename-form" onsubmit={submitRename}>
        <input
          bind:this={inputEl}
          bind:value={draft}
          class="rename-input"
          type="text"
          aria-label={i18n.t('renameAria', { name: entry.name })}
          onkeydown={onRenameKeydown}
          onblur={onCancelRename}
          onpointerdown={(e) => e.stopPropagation()}
        />
      </form>
    {:else}
      <span class="label" title={entry.name}>{displayEntryName(entry, showExtensions)}</span>
    {/if}
  </span>

  {#if visibleCols.has('size')}
    <span class="cell-num col-size">{pendingDir ? '…' : sizeInfo ? formatBytesAlways(sizeInfo.size, locale) : formatSize(entry.size, false, locale)}</span>
  {/if}
  {#if visibleCols.has('allocated')}
    <span class="cell-num col-allocated">{pendingDir ? '…' : sizeInfo ? formatBytesAlways(sizeInfo.allocated, locale) : formatBytesAlways(entry.size, locale)}</span>
  {/if}
  {#if visibleCols.has('files')}
    <span class="cell-num col-files">{!entry.isDir ? '—' : pendingDir || !sizeInfo ? '…' : formatCount(sizeInfo.files, locale)}</span>
  {/if}
  {#if visibleCols.has('folders')}
    <span class="cell-num col-folders">{!entry.isDir ? '—' : pendingDir || !sizeInfo ? '…' : formatCount(sizeInfo.folders, locale)}</span>
  {/if}
  {#if visibleCols.has('percent')}
    <span class="cell-pct col-percent">
      <span class="pct-track" aria-hidden="true"><span class="pct-fill" style="transform: scaleX({scaleRatio})"></span></span>
      <span class="pct-text">{formatPercent(percent, locale)}</span>
    </span>
  {/if}
  {#if visibleCols.has('modified')}
    <span class="cell-date col-modified">{formattedModified}</span>
  {/if}
</div>
