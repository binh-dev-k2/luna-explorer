<script lang="ts">
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { ColumnKey } from '../lib/stores/columns.svelte';
  import { formatBytesAlways, formatCount, formatPercent } from '../lib/utils/format';

  type I18nStore = ReturnType<typeof createI18nStore>;

  interface Props {
    path: string;
    totalSize: number;
    totalAllocated: number;
    totalFiles: number;
    totalFolders: number;
    visibleCols: ReadonlySet<ColumnKey>;
    i18n: I18nStore;
  }

  let {
    path, totalSize, totalAllocated, totalFiles, totalFolders, visibleCols, i18n,
  }: Props = $props();

  const locale = $derived(i18n.intlLocale);
  const formattedSize = $derived(formatBytesAlways(totalSize, locale));
</script>

<div class="summary-bar" role="region" aria-label={i18n.t('summaryTotal', { size: formattedSize })}>
  <span class="summary-root col-name">
    <span class="summary-label" title={path}>{path || '—'}</span>
  </span>
  {#if visibleCols.has('size')}<span class="cell-num col-size">{formattedSize}</span>{/if}
  {#if visibleCols.has('allocated')}<span class="cell-num col-allocated">{formatBytesAlways(totalAllocated, locale)}</span>{/if}
  {#if visibleCols.has('files')}<span class="cell-num col-files">{formatCount(totalFiles, locale)}</span>{/if}
  {#if visibleCols.has('folders')}<span class="cell-num col-folders">{formatCount(totalFolders, locale)}</span>{/if}
  {#if visibleCols.has('percent')}
    <span class="cell-pct col-percent">
      <span class="pct-track" aria-hidden="true">
        <span class="pct-fill" style="transform: scaleX(1)"></span>
      </span>
      <span class="pct-text">{formatPercent(100, locale)}</span>
    </span>
  {/if}
  {#if visibleCols.has('modified')}<span class="cell-date col-modified">{i18n.t('summaryTotal', { size: formattedSize })}</span>{/if}
</div>
