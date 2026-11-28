<script lang="ts">
  import { onDestroy } from 'svelte';
  import { copyText, type ViewMode } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { ColumnsStore } from '../lib/stores/columns.svelte';
  import type { SettingsStore } from '../lib/stores/settings.svelte';
  import { compactBreadcrumbs, createLabelMeasurer } from '../lib/utils/breadcrumbs';
  import { splitBreadcrumbs } from '../lib/utils/format';
  import ColumnPicker from './ColumnPicker.svelte';

  type I18nStore = ReturnType<typeof createI18nStore>;

  interface Props {
    path: string; canGoBack: boolean; canGoForward: boolean; canGoUp: boolean;
    loading: boolean; columns: ColumnsStore; settings?: SettingsStore;
    viewMode?: ViewMode; previewOpen?: boolean; i18n: I18nStore;
    onBack: () => void; onForward: () => void; onUp: () => void; onRefresh: () => void;
    onNavigate: (target: string) => void; onToggleSearch?: () => void;
    onNewFile?: () => void; onNewFolder: () => void; onCycleViewMode?: () => void; onTogglePreview?: () => void;
  }

  let {
    path, canGoBack, canGoForward, canGoUp, loading, columns, settings,
    viewMode = 'details', previewOpen = false, i18n,
    onBack, onForward, onUp, onRefresh, onNavigate, onToggleSearch, onNewFile, onNewFolder, onCycleViewMode, onTogglePreview,
  }: Props = $props();

  const viewLabel = $derived(
    viewMode === 'grid192' ? i18n.t('viewGrid192') : viewMode === 'grid96' ? i18n.t('viewGrid96') : i18n.t('viewDetails'),
  );

  let editing = $state(false);
  let draft = $state('');
  let copied = $state(false);
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  let inputEl: HTMLInputElement | undefined = $state();
  let colPicker: ColumnPicker | undefined = $state();
  let crumbsEl: HTMLElement | undefined = $state();
  let overflowEl: HTMLDivElement | undefined = $state();
  let crumbsWidth = $state(0);
  const measurer = createLabelMeasurer();
  const crumbs = $derived(splitBreadcrumbs(path));
  const compact = $derived(compactBreadcrumbs(crumbs, crumbsWidth, { measureLabel: measurer.measure }));

  function hideOverflow() {
    if (overflowEl?.matches?.(':popover-open') && typeof overflowEl.hidePopover === 'function') {
      overflowEl.hidePopover();
    }
  }

  $effect(() => {
    const el = crumbsEl;
    if (!el) return;
    const sample = el.querySelector('.crumb-btn');
    if (sample) measurer.setFont(getComputedStyle(sample).font);
    const sync = () => (crumbsWidth = el.clientWidth);
    sync();
    const obs = new ResizeObserver(sync);
    obs.observe(el);
    return () => obs.disconnect();
  });
  $effect(() => { void path; if (compact.hidden.length === 0) hideOverflow(); else hideOverflow(); });

  onDestroy(() => { if (copiedTimer !== undefined) clearTimeout(copiedTimer); });
  export function toggleColumnPicker() { colPicker?.toggle(); }

  export function focusEdit() {
    hideOverflow();
    draft = path;
    editing = true;
    queueMicrotask(() => { inputEl?.focus(); inputEl?.select(); });
  }

  function pickHiddenCrumb(target: string) {
    hideOverflow();
    onNavigate(target);
  }

  async function handleCopyPath() {
    if (!path) return;
    try {
      await copyText(path);
      copied = true;
      if (copiedTimer !== undefined) clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => { copied = false; copiedTimer = undefined; }, 1400);
    } catch { /* clipboard write best-effort */ }
  }

  function submitEdit(event: SubmitEvent) {
    event.preventDefault();
    const trimmed = draft.trim();
    editing = false;
    if (trimmed) onNavigate(trimmed);
  }

  function handleKeydown(event: KeyboardEvent) { if (event.key === 'Escape') editing = false; }
</script>

<div class="address-bar">
  <div class="address-bar-inner">
    <div class="nav-buttons">
      <button type="button" class="nav-btn" aria-label={i18n.t('navBack')} disabled={!canGoBack} onclick={onBack}>
        <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6"><path d="M10 3 5 8l5 5" /></svg>
      </button>
      <button type="button" class="nav-btn" aria-label={i18n.t('navForward')} disabled={!canGoForward} onclick={onForward}>
        <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6"><path d="M6 3l5 5-5 5" /></svg>
      </button>
      <button type="button" class="nav-btn" aria-label={i18n.t('navUp')} disabled={!canGoUp} onclick={onUp}>
        <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6"><path d="M3 10l5-5 5 5" /></svg>
      </button>
      <button type="button" class="nav-btn" aria-label={i18n.t('navRefresh')} onclick={onRefresh}>
        {#if loading}
          <span class="mono-num">…</span>
        {:else}
          <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M13.5 8a5.5 5.5 0 1 1-1.4-3.7M13.5 2.5v3h-3" /></svg>
        {/if}
      </button>
    </div>

    {#if editing}
      <form class="path-form" onsubmit={submitEdit}>
        <label class="visually-hidden" for="address-input">{i18n.t('addressLabel')}</label>
        <input
          id="address-input" bind:this={inputEl} bind:value={draft}
          type="text" class="path-input" onkeydown={handleKeydown} onblur={() => (editing = false)}
        />
      </form>
    {:else}
      <div class="breadcrumb-box">
        <nav bind:this={crumbsEl} aria-label={i18n.t('currentPathAria')} class="crumbs">
          {#if compact.root}
            <button type="button" class="crumb-btn" class:crumb-current={compact.tail.length === 0}
              title={compact.root.path} onclick={() => onNavigate(compact.root!.path)}>{compact.root.label}</button>
          {/if}
          {#if compact.hidden.length > 0}
            {#if compact.root}<span class="sep" aria-hidden="true">›</span>{/if}
            <button type="button" class="crumb-btn crumb-ellipsis" popovertarget="luna-crumb-overflow"
              aria-label={i18n.t('breadcrumbMoreAria')} title={compact.hidden.map((c) => c.label).join(' › ')}>…</button>
          {/if}
          {#each compact.tail as crumb, idx (crumb.path)}
            {#if compact.root || compact.hidden.length > 0 || idx > 0}<span class="sep" aria-hidden="true">›</span>{/if}
            <button type="button" class="crumb-btn" class:crumb-current={idx === compact.tail.length - 1}
              title={crumb.path} onclick={() => onNavigate(crumb.path)}>{crumb.label}</button>
          {/each}
          <button type="button" class="crumbs-spacer" aria-label={i18n.t('editPath')} tabindex="-1" onclick={focusEdit}></button>
        </nav>
        <div bind:this={overflowEl} id="luna-crumb-overflow" popover="auto" class="crumb-overflow-popover">
          {#each compact.hidden as seg (seg.path)}
            <button type="button" class="crumb-overflow-item" title={seg.path} onclick={() => pickHiddenCrumb(seg.path)}>
              <svg aria-hidden="true" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5">
                <path d="M2 4.5a1 1 0 0 1 1-1h3l1.5 1.5H13a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1z" />
              </svg>
              <span>{seg.label}</span>
            </button>
          {/each}
        </div>
        <kbd class="kbd-hint" aria-hidden="true">Ctrl L</kbd>
        <button type="button" class="edit-btn" class:copied aria-label={i18n.t('ctxCopyPath')}
          title={copied ? i18n.t('pathCopied') : i18n.t('ctxCopyPath')} disabled={!path} onclick={handleCopyPath}>
          {#if copied}
            <svg aria-hidden="true" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.7"><path d="M3.5 8.5 6.5 11.5 12.5 4.5" /></svg>
          {:else}
            <svg aria-hidden="true" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="5.5" y="5.5" width="8" height="8" rx="1.5" /><path d="M10.5 5.5V3.5A1.5 1.5 0 0 0 9 2H3.5A1.5 1.5 0 0 0 2 3.5V9a1.5 1.5 0 0 0 1.5 1.5h2" /></svg>
          {/if}
        </button>
        <button type="button" class="edit-btn" aria-label={i18n.t('editPath')} title={i18n.t('editPath')} onclick={focusEdit}>
          <svg aria-hidden="true" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M11.5 2.5a1.5 1.5 0 0 1 2.1 2.1L5.2 13l-2.7.5.5-2.7 8.5-8.3z" /></svg>
        </button>
      </div>
    {/if}

    <div class="scan-controls">
      <button type="button" class="nav-btn" aria-label={i18n.t('searchTitle')} title={`${i18n.t('searchTitle')} (Ctrl+F)`} onclick={onToggleSearch}>
        <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5"><circle cx="7" cy="7" r="4.5" /><path d="m10.5 10.5 3 3" /></svg>
      </button>
      <button type="button" class="nav-btn" aria-label={i18n.t('newFile')} title={`${i18n.t('newFile')} (Ctrl+Alt+N)`} disabled={!path} onclick={onNewFile}>
        <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M4 2h5.5L13 5.5V14H4zM9.5 2v3.5H13M8.5 8.5v3M7 10h3" /></svg>
      </button>
      <button type="button" class="nav-btn" aria-label={i18n.t('newFolder')} title={`${i18n.t('newFolder')} (Ctrl+Shift+N)`} disabled={!path} onclick={onNewFolder}>
        <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M2 4.5a1 1 0 0 1 1-1h3l1.5 1.5H13a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1zM8 7.5v3.5M6.25 9.25h3.5" /></svg>
      </button>
      <button type="button" class="nav-btn" aria-label={viewLabel} title={`${i18n.t('viewModeLabel')}: ${viewLabel}`} onclick={onCycleViewMode}>
        {#if viewMode === 'details'}
          <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M3 4h10M3 8h10M3 12h10" /></svg>
        {:else}
          <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1" /><rect x="9" y="2.5" width="4.5" height="4.5" rx="1" /><rect x="2.5" y="9" width="4.5" height="4.5" rx="1" /><rect x="9" y="9" width="4.5" height="4.5" rx="1" /></svg>
        {/if}
      </button>
      <button type="button" class="nav-btn" class:active-toggle={previewOpen} aria-pressed={previewOpen}
        aria-label={i18n.t('togglePreview')} title={`${i18n.t('togglePreview')} (Alt+P)`} onclick={onTogglePreview}>
        <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="2" y="2.5" width="12" height="11" rx="2" /><path d="M10 2.5v11" /></svg>
      </button>
      <ColumnPicker bind:this={colPicker} {columns} {settings} {i18n} />
    </div>
  </div>
</div>

<style>
  .crumb-btn.crumb-current { color: var(--text-primary); font-weight: 500; flex: 0 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .crumb-ellipsis { anchor-name: --luna-crumb-overflow; font-weight: 600; letter-spacing: 0.04em; }
  .crumbs-spacer { flex: 1 0 10px; min-width: 10px; height: 24px; border: 0; padding: 0; background: transparent; cursor: text; }
  .crumb-overflow-popover[popover] {
    min-inline-size: 180px; max-inline-size: min(340px, 80vw); max-height: 280px; overflow-y: auto; padding: 6px;
    border: 1px solid var(--border-strong); border-radius: 10px; background: var(--bg-chrome);
    color: var(--text-primary); box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35);
  }
  @supports (position-area: block-end) {
    .crumb-overflow-popover[popover] {
      position-anchor: --luna-crumb-overflow; inset: auto; margin: 6px 0 0;
      position-area: block-end span-inline-end; position-try-fallbacks: flip-block, flip-inline, flip-block flip-inline;
    }
  }
  .crumb-overflow-item {
    width: 100%; min-block-size: 28px; padding: 4px 8px; border: 0; border-radius: 6px; background: transparent;
    color: var(--text-primary); font-size: 12.5px; text-align: left; cursor: pointer;
    display: flex; align-items: center; gap: 8px;
  }
  .crumb-overflow-item:hover { background: var(--bg-surface); }
  .crumb-overflow-item svg { flex-shrink: 0; color: var(--folder-color); }
  .crumb-overflow-item span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
