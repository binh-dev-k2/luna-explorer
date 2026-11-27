<script lang="ts">
  import type { ShellMenuItem } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';

  interface SubPanel {
    parentId: number;
    items: ShellMenuItem[];
    x: number;
    y: number;
  }

  let {
    items,
    loading,
    i18n,
    onSelect,
  }: {
    items: ShellMenuItem[];
    loading: boolean;
    i18n: ReturnType<typeof createI18nStore>;
    onSelect: (cmdId: number) => void;
  } = $props();

  let panels = $state<SubPanel[]>([]);

  $effect(() => {
    void items;
    panels = [];
  });

  function openSubmenu(level: number, item: ShellMenuItem, el: HTMLElement) {
    if (item.children.length === 0) {
      panels = panels.slice(0, level);
      return;
    }
    const r = el.getBoundingClientRect();
    const w = 224;
    const h = Math.min(340, item.children.length * 28 + 10);
    const x = r.right + 4 + w <= window.innerWidth - 8 ? r.right + 4 : Math.max(8, r.left - w - 4);
    const y = Math.max(8, Math.min(r.top - 4, window.innerHeight - h - 8));
    panels = [...panels.slice(0, level), { parentId: item.id, items: item.children, x, y }];
  }

  function handleItemKey(ev: KeyboardEvent, level: number, item: ShellMenuItem) {
    if (ev.key === 'ArrowRight' && item.children.length > 0) {
      ev.preventDefault();
      ev.stopPropagation();
      openSubmenu(level, item, ev.currentTarget as HTMLElement);
    } else if (ev.key === 'ArrowLeft' && level > 0) {
      ev.preventDefault();
      ev.stopPropagation();
      panels = panels.slice(0, level - 1);
    }
  }
</script>

{#snippet renderList(list: ShellMenuItem[], level: number)}
  {#each list as item, idx (`${level}-${item.id}-${idx}`)}
    {#if item.separator}
      <hr class="ctx-sep" />
    {:else}
      {@const hasChildren = item.children.length > 0}
      {@const expanded = panels[level]?.parentId === item.id}
      <button type="button" role="menuitem" class="ctx-addon-item" class:open={expanded}
        disabled={item.disabled} aria-haspopup={hasChildren ? 'menu' : undefined}
        aria-expanded={hasChildren ? expanded : undefined}
        onmouseenter={(e) => openSubmenu(level, item, e.currentTarget)}
        onfocus={(e) => !hasChildren && (panels = panels.slice(0, level)) && void e}
        onkeydown={(e) => handleItemKey(e, level, item)}
        onclick={(e) => hasChildren ? openSubmenu(level, item, e.currentTarget) : !item.disabled && onSelect(item.id)}>
        <span class="ctx-icon">{#if item.icon}<img src={item.icon} alt="" />{/if}</span>
        <span class="ctx-addon-label">{item.label}</span>
        {#if hasChildren}<span class="ctx-arrow" aria-hidden="true">▸</span>{/if}
      </button>
    {/if}
  {/each}
{/snippet}

{#if loading}
  <div class="ctx-loading" role="status"><span class="ctx-dot" aria-hidden="true"></span><span>{i18n.t('ctxLoadingAddons')}</span></div>
{:else if items.length > 0}
  <div class="ctx-addons-scroll">{@render renderList(items, 0)}</div>
  {#each panels as panel, pi (panel.parentId)}
    <div class="ctx-submenu" role="menu" tabindex="-1" aria-label={i18n.t('ctxAddonsSubmenuAria')}
      style:left={`${panel.x}px`} style:top={`${panel.y}px`}>
      {@render renderList(panel.items, pi + 1)}
    </div>
  {/each}
{/if}

<style>
  .ctx-sep { border: none; border-top: 1px solid var(--border-subtle); margin: 4px 6px; }
  .ctx-loading {
    display: flex; align-items: center; gap: 8px; padding: 6px 10px;
    color: var(--text-muted); font-size: 11px;
  }
  .ctx-dot {
    width: 6px; height: 6px; border-radius: 50%; background: var(--accent);
    animation: ctx-pulse 1s ease-in-out infinite;
  }
  @keyframes ctx-pulse { 0%, 100% { opacity: 0.35; } 50% { opacity: 1; } }
  .ctx-addons-scroll { max-height: min(320px, 42vh); overflow-y: auto; overflow-x: hidden; }
  .ctx-addon-item {
    display: flex; align-items: center; gap: 8px; width: 100%; padding: 5px 9px;
    border: 0; border-radius: 6px; background: transparent; color: inherit;
    font: inherit; text-align: left; cursor: pointer;
    transition: background var(--dur-fast) var(--ease-orca);
  }
  .ctx-addon-item:hover:not(:disabled), .ctx-addon-item:focus-visible:not(:disabled),
  .ctx-addon-item.open { background: var(--accent-tint); outline: none; }
  .ctx-addon-item:disabled { opacity: 0.45; cursor: default; }
  .ctx-icon { width: 16px; height: 16px; flex: 0 0 16px; display: grid; place-items: center; }
  .ctx-icon img { width: 16px; height: 16px; object-fit: contain; display: block; }
  .ctx-addon-label { flex: 1 1 auto; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ctx-arrow { color: var(--text-muted); font-size: 11px; margin-left: 6px; }
  .ctx-submenu {
    position: fixed; z-index: 10; min-width: 210px; max-width: min(300px, calc(100vw - 16px));
    max-height: min(340px, 50vh); overflow-y: auto; padding: 4px;
    background: var(--bg-elevated); color: var(--text-primary);
    border: 1px solid var(--border-strong); border-radius: 10px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55); font-size: 12px; outline: none;
  }
</style>
