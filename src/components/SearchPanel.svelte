<script lang="ts">
  import type { SearchHit } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { SearchStore } from '../lib/stores/search.svelte';
  import { formatSize } from '../lib/utils/format';

  let { search, currentPath, i18n, onOpenHit, onRevealDir }: {
    search: SearchStore; currentPath: string; i18n: ReturnType<typeof createI18nStore>;
    onOpenHit: (hit: SearchHit) => void; onRevealDir: (dir: string, name: string) => void;
  } = $props();

  let dialogEl: HTMLDialogElement | undefined = $state();
  let inputEl: HTMLInputElement | undefined = $state();
  const chips = ['ext:pdf', 'size:>10mb', 'dm:today'] as const;
  const searchError = $derived(search.error !== null ? i18n.tError(search.error) : null);

  $effect(() => {
    const el = dialogEl;
    if (!el) return;
    if (search.open && !el.open) {
      el.showModal();
      queueMicrotask(() => { inputEl?.focus(); inputEl?.select(); });
    } else if (!search.open && el.open) el.close();
  });

  function appendChip(token: string) {
    const cur = search.query.trim();
    if (cur.toLowerCase().includes(token)) return;
    search.setQuery(cur ? `${cur} ${token}` : token, currentPath);
    inputEl?.focus();
  }

  function handleKeydown(ev: KeyboardEvent) {
    if (ev.key === 'ArrowDown') { ev.preventDefault(); search.moveActive(1); }
    else if (ev.key === 'ArrowUp') { ev.preventDefault(); search.moveActive(-1); }
    else if (ev.key === 'Enter' && search.hits[search.activeIndex]) {
      ev.preventDefault();
      pickHit(search.hits[search.activeIndex], ev.ctrlKey);
    }
  }

  function pickHit(hit: SearchHit, revealOnly: boolean) {
    search.closePanel();
    if (revealOnly) onRevealDir(hit.parentDir, hit.name);
    else onOpenHit(hit);
  }
</script>

<dialog bind:this={dialogEl} class="search-dialog" aria-label={i18n.t('searchTitle')}
  oncancel={(e) => { e.preventDefault(); search.closePanel(); }}
  onclick={(e) => { if (e.target === dialogEl) search.closePanel(); }}>
  <div class="search-head">
    <input bind:this={inputEl} type="search" class="search-input" value={search.query}
      placeholder={i18n.t('searchPlaceholder')} aria-label={i18n.t('searchTitle')}
      oninput={(e) => search.setQuery(e.currentTarget.value, currentPath)} onkeydown={handleKeydown} />
    <div class="scope-group" role="group">
      <button type="button" class="scope-btn" class:active={search.scopeMode === 'folder'}
        onclick={() => search.setScopeMode('folder', currentPath)}>{i18n.t('searchScopeFolder')}</button>
      <button type="button" class="scope-btn" class:active={search.scopeMode === 'drive'}
        onclick={() => search.setScopeMode('drive', currentPath)}>{i18n.t('searchScopeDrive')}</button>
      <button type="button" class="scope-btn" class:active={search.scopeMode === 'all'}
        onclick={() => search.setScopeMode('all', currentPath)}>{i18n.t('searchScopeAll')}</button>
    </div>
    <button type="button" class="close-btn" aria-label={i18n.t('closeNotice')} onclick={() => search.closePanel()}>✕</button>
  </div>
  <div class="search-meta">
    <div class="chip-row">
      {#each chips as chip (chip)}
        <button type="button" class="hint-chip" onclick={() => appendChip(chip)}>{chip}</button>
      {/each}
    </div>
    <span class="meta-stat mono-num">
      {#if search.loading}{i18n.t('searchLoading')}
      {:else if search.query.trim()}{i18n.t('searchCount', { count: search.hits.length })}{search.elapsedMs !== null ? ` · ${search.elapsedMs} ms` : ''}{/if}
    </span>
  </div>
  {#if search.adminRequired}
    <div class="search-notice" role="status">{i18n.t('searchAdminNotice')}</div>
  {/if}
  <div class="search-results" role="listbox" aria-label={i18n.t('searchTitle')}>
    {#if searchError}
      <p class="search-state error" role="alert">{searchError}</p>
    {:else if search.loading && search.hits.length === 0}
      <p class="search-state">{i18n.t('searchLoading')}</p>
    {:else if !search.query.trim()}
      <p class="search-state">{i18n.t('searchEmpty')}</p>
    {:else if search.hits.length === 0}
      <p class="search-state">{i18n.t('searchNoResults')}</p>
    {:else}
      {#each search.hits as hit, i (hit.path)}
        <div class="hit-row" class:active={i === search.activeIndex} role="option" aria-selected={i === search.activeIndex}>
          <button type="button" class="hit-main" onclick={() => pickHit(hit, false)} onmouseenter={() => search.setActiveIndex(i)}>
            <span class="hit-name" class:dir={hit.isDir}>{hit.name}</span>
            <span class="hit-path">{hit.parentDir}</span>
          </button>
          <span class="hit-size mono-num">{formatSize(hit.size, hit.isDir, i18n.intlLocale)}</span>
          <button type="button" class="reveal-btn" title={i18n.t('searchRevealFolder')} aria-label={i18n.t('searchRevealFolder')}
            onclick={() => pickHit(hit, true)}>↗</button>
        </div>
      {/each}
    {/if}
  </div>
</dialog>

<style>
  dialog.search-dialog[open] {
    width: min(720px, 94vw); max-height: 78vh; padding: 0; border: 1px solid var(--border-strong);
    border-radius: 12px; background: var(--bg-chrome); color: var(--text-primary);
    display: flex; flex-direction: column; overflow: hidden; box-shadow: 0 20px 56px rgba(0, 0, 0, 0.55);
  }
  dialog.search-dialog::backdrop { background: rgba(0, 0, 0, 0.55); }
  .search-head { display: flex; align-items: center; gap: 8px; padding: 10px 12px; border-bottom: 1px solid var(--border-subtle); }
  .search-input {
    flex: 1; min-width: 0; height: 32px; padding: 0 10px; border: 1px solid var(--border-strong);
    border-radius: 8px; background: var(--bg-app); color: var(--text-primary); font-size: 13px;
  }
  .scope-group { display: inline-flex; border: 1px solid var(--border-subtle); border-radius: 8px; overflow: hidden; flex-shrink: 0; }
  .scope-btn { border: 0; padding: 5px 8px; background: transparent; color: var(--text-secondary); font-size: 11.5px; cursor: pointer; }
  .scope-btn.active { background: var(--accent-tint); color: var(--accent-strong); font-weight: 600; }
  .close-btn { border: 0; width: 26px; height: 26px; border-radius: 6px; background: transparent; color: var(--text-muted); cursor: pointer; }
  .close-btn:hover { background: var(--bg-surface); color: var(--text-primary); }
  .search-meta { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 6px 12px; border-bottom: 1px solid var(--border-subtle); }
  .chip-row { display: flex; gap: 6px; flex-wrap: wrap; }
  .hint-chip {
    padding: 2px 8px; border: 1px solid var(--border-subtle); border-radius: 999px; background: var(--bg-surface);
    color: var(--text-secondary); font-family: var(--font-mono); font-size: 11px; cursor: pointer;
  }
  .hint-chip:hover { border-color: var(--border-strong); color: var(--text-primary); }
  .meta-stat { font-size: 11px; color: var(--text-muted); white-space: nowrap; }
  .search-notice {
    padding: 6px 12px; font-size: 11.5px; color: var(--text-secondary);
    background: var(--accent-tint); border-bottom: 1px solid var(--border-subtle);
  }
  .search-results { flex: 1; min-height: 120px; overflow-y: auto; padding: 6px; display: flex; flex-direction: column; gap: 2px; }
  .search-state { margin: 24px 12px; text-align: center; color: var(--text-secondary); font-size: 12.5px; }
  .search-state.error { color: var(--danger); }
  .hit-row { display: flex; align-items: center; gap: 8px; border-radius: 7px; padding: 2px 6px; }
  .hit-row.active { background: var(--accent-tint); }
  .hit-main { flex: 1; min-width: 0; border: 0; background: transparent; text-align: left; padding: 4px; cursor: pointer; display: flex; flex-direction: column; gap: 1px; }
  .hit-name { font-size: 12.5px; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hit-name.dir { color: var(--folder-color); }
  .hit-path { font-size: 11px; color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hit-size { font-size: 11px; color: var(--text-secondary); flex-shrink: 0; }
  .reveal-btn { border: 0; width: 24px; height: 24px; border-radius: 5px; background: transparent; color: var(--text-muted); cursor: pointer; flex-shrink: 0; }
  .reveal-btn:hover { background: var(--bg-surface); color: var(--text-primary); }
</style>
