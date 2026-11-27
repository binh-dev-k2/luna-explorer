<script lang="ts">
  import type { QuickAccessItem } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { TabItem } from '../lib/stores/tabManager.svelte';
  import { QUICK_KIND_PATHS, resolveTabIconKind } from '../lib/utils/sidebarHelpers';

  let {
    tabs,
    activeTabId,
    quickAccess = [],
    i18n,
    onSelect,
    onClose,
    onNewTab,
  }: {
    tabs: TabItem[];
    activeTabId: string;
    quickAccess?: readonly QuickAccessItem[];
    i18n: ReturnType<typeof createI18nStore>;
    onSelect: (id: string) => void;
    onClose: (id: string) => void;
    onNewTab: () => void;
  } = $props();
</script>

<div class="tab-bar" role="tablist" aria-label={i18n.t('tabBarAria')}>
  <div class="tab-scroll">
    {#each tabs as tab (tab.id)}
      {@const active = tab.id === activeTabId}
      {@const iconKind = resolveTabIconKind(tab.snapshot.path, quickAccess)}
      <div class="tab-item" class:active>
        <button
          type="button"
          role="tab"
          aria-selected={active}
          class="tab-select"
          title={tab.snapshot.path || i18n.t('homeTab')}
          onclick={() => onSelect(tab.id)}
          onauxclick={(e) => { if (e.button === 1 && tabs.length > 1) onClose(tab.id); }}
        >
          <svg
            class="tab-icon"
            class:folder={iconKind === 'folder'}
            aria-hidden="true"
            viewBox="0 0 16 16"
            width="14"
            height="14"
            fill="none"
            stroke="currentColor"
            stroke-width="1.35"
            stroke-linecap="round"
            stroke-linejoin="round"
          ><path d={QUICK_KIND_PATHS[iconKind] ?? QUICK_KIND_PATHS.folder} /></svg>
          <span class="tab-label">{tab.title}</span>
        </button>
        {#if tabs.length > 1}
          <button
            type="button"
            class="tab-close"
            aria-label={i18n.t('closeTab')}
            onclick={() => onClose(tab.id)}
          >✕</button>
        {/if}
      </div>
    {/each}
  </div>
  <button
    type="button"
    class="tab-add"
    aria-label={i18n.t('newTab')}
    title={`${i18n.t('newTab')} (Ctrl+T)`}
    onclick={onNewTab}
  >+</button>
</div>

<style>
  .tab-bar {
    display: flex; align-items: stretch; gap: 4px; padding: 3px 8px 0;
    min-block-size: 30px; background: var(--bg-chrome); border-bottom: 1px solid var(--border-subtle);
  }
  .tab-scroll {
    flex: 1; min-width: 0; display: flex; align-items: stretch; gap: 4px;
    overflow-x: auto; scrollbar-width: none;
  }
  .tab-scroll::-webkit-scrollbar { display: none; }
  .tab-item {
    display: inline-flex; align-items: center; max-width: 196px; min-width: 84px;
    border: 1px solid transparent; border-bottom: 0; border-radius: 7px 7px 0 0;
    background: transparent; color: var(--text-secondary);
    transition: background var(--dur-fast) var(--ease-orca), color var(--dur-fast) var(--ease-orca);
  }
  .tab-item:hover { background: var(--bg-panel); color: var(--text-primary); }
  .tab-item.active {
    background: var(--bg-app); color: var(--text-primary);
    border-color: var(--border-subtle); box-shadow: inset 0 2px 0 var(--accent);
  }
  .tab-select {
    flex: 1; min-width: 0; padding: 4px 8px; border: 0; background: transparent;
    color: inherit; font-size: 12px; font-weight: 500; text-align: left; cursor: pointer;
    display: flex; align-items: center; gap: 6px;
  }
  .tab-icon {
    flex-shrink: 0; color: var(--text-muted);
    transition: color var(--dur-fast) var(--ease-orca), opacity var(--dur-fast) var(--ease-orca);
  }
  .tab-item:hover .tab-icon { color: var(--text-secondary); }
  .tab-item.active .tab-icon { color: var(--accent-strong); }
  .tab-icon.folder { color: var(--folder-color); opacity: 0.82; }
  .tab-item.active .tab-icon.folder, .tab-item:hover .tab-icon.folder { color: var(--folder-color); opacity: 1; }
  .tab-label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tab-close {
    flex-shrink: 0; width: 20px; height: 20px; margin-right: 4px; border: 0; border-radius: 4px;
    background: transparent; color: var(--text-muted); font-size: 10px; cursor: pointer;
    display: grid; place-items: center;
  }
  .tab-close:hover { background: var(--bg-surface); color: var(--text-primary); }
  .tab-add {
    flex-shrink: 0; width: 26px; height: 24px; margin: 2px 0; border: 1px solid transparent;
    border-radius: 6px; background: transparent; color: var(--text-secondary);
    font-size: 15px; line-height: 1; cursor: pointer; display: grid; place-items: center;
  }
  .tab-add:hover { background: var(--bg-surface); border-color: var(--border-subtle); color: var(--text-primary); }
</style>
