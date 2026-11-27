<script lang="ts">
  import type { ShellMenuItem } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import { clampFlyoutToRect, handleMenuArrowNav, placeFlyoutBeside, type FlyoutPos } from '../lib/utils/contextMenu';

  interface SubPanel { parentId: number; items: ShellMenuItem[]; x: number; y: number; }

  let {
    menuId = 0, items, loading, error = false, i18n, onRequestLoad, onSelect,
  }: {
    menuId?: number; items: ShellMenuItem[]; loading: boolean; error?: boolean;
    i18n: ReturnType<typeof createI18nStore>; onRequestLoad?: () => void; onSelect: (cmdId: number) => void;
  } = $props();

  let triggerEl = $state<HTMLButtonElement | undefined>(undefined);
  let rootPanelEl = $state<HTMLDivElement | undefined>(undefined);
  let rootOpen = $state(false);
  let rootPos = $state<FlyoutPos>({ x: 0, y: 0, anchorTop: 0, anchorLeft: 0, anchorRight: 0 });
  let panels = $state<SubPanel[]>([]);
  let hoverTimer: ReturnType<typeof setTimeout> | null = null;

  function clearTimer() { if (hoverTimer !== null) { clearTimeout(hoverTimer); hoverTimer = null; } }
  export function close() { clearTimer(); rootOpen = false; panels = []; }
  $effect(() => { void menuId; close(); return () => clearTimer(); });
  $effect(() => { void items; panels = []; });
  $effect(() => {
    if (!rootOpen || !rootPanelEl) return;
    void items; void loading; void error;
    const next = clampFlyoutToRect(rootPos, rootPanelEl.getBoundingClientRect());
    if (next) rootPos = next;
  });
  function openRoot(focusFirst = false) {
    clearTimer();
    if (triggerEl) rootPos = placeFlyoutBeside(triggerEl.getBoundingClientRect(), 240, 120);
    rootOpen = true;
    onRequestLoad?.();
    if (focusFirst) queueMicrotask(() => rootPanelEl?.querySelector<HTMLButtonElement>('[role="menuitem"]:not(:disabled)')?.focus());
  }
  function scheduleOpenRoot() {
    if (rootOpen) { onRequestLoad?.(); return; }
    clearTimer();
    hoverTimer = setTimeout(() => openRoot(false), 90);
  }

  function openSubmenu(level: number, item: ShellMenuItem, el: HTMLElement) {
    if (item.children.length === 0) { panels = panels.slice(0, level); return; }
    const pos = placeFlyoutBeside(el.getBoundingClientRect(), 224, Math.min(340, item.children.length * 28 + 10));
    panels = [...panels.slice(0, level), { parentId: item.id, items: item.children, x: pos.x, y: pos.y }];
  }

  function handleTriggerKey(ev: KeyboardEvent) {
    if (ev.key === 'ArrowRight' || ev.key === 'Enter' || ev.key === ' ') {
      ev.preventDefault(); ev.stopPropagation(); openRoot(true);
    }
  }

  function handleSubKey(ev: KeyboardEvent, level: number, item: ShellMenuItem) {
    const btn = ev.currentTarget as HTMLButtonElement;
    const container = btn.closest<HTMLElement>('.ctx-submenu');
    const list = container ? Array.from(container.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)')) : [];
    if (handleMenuArrowNav(ev, list, btn)) { ev.stopPropagation(); return; }
    if (ev.key === 'ArrowRight' && item.children.length > 0) {
      ev.preventDefault(); ev.stopPropagation(); openSubmenu(level, item, btn);
    } else if (ev.key === 'ArrowLeft') {
      ev.preventDefault(); ev.stopPropagation();
      if (level > 0) panels = panels.slice(0, level - 1);
      else { close(); triggerEl?.focus(); }
    }
  }
</script>

{#snippet renderList(list: ShellMenuItem[], level: number)}
  {#each list as item, idx (`${level}-${item.id}-${idx}`)}
    {#if !item.separator}
      {@const hasChildren = item.children.length > 0}
      {@const expanded = panels[level]?.parentId === item.id}
      <button type="button" role="menuitem" class="ctx-addon-item" class:open={expanded}
        disabled={item.disabled} aria-haspopup={hasChildren ? 'menu' : undefined}
        aria-expanded={hasChildren ? expanded : undefined}
        onmouseenter={(e) => openSubmenu(level, item, e.currentTarget)}
        onfocus={() => !hasChildren && (panels = panels.slice(0, level))}
        onkeydown={(e) => handleSubKey(e, level, item)}
        onclick={(e) => hasChildren ? openSubmenu(level, item, e.currentTarget) : !item.disabled && onSelect(item.id)}>
        <span class="ctx-icon">{#if item.icon}<img src={item.icon} alt="" />{/if}</span>
        <span class="ctx-addon-label">{item.label}</span>
        {#if hasChildren}<span class="ctx-arrow" aria-hidden="true">▸</span>{/if}
      </button>
    {/if}
  {/each}
{/snippet}

<button bind:this={triggerEl} type="button" role="menuitem" class="ctx-addon-trigger" class:open={rootOpen}
  aria-haspopup="menu" aria-expanded={rootOpen}
  onmouseenter={scheduleOpenRoot} onmouseleave={clearTimer}
  onkeydown={handleTriggerKey} onclick={() => openRoot(true)}>
  <span>{i18n.t('ctxAddonsLabel')}</span>
  <span class="ctx-arrow" aria-hidden="true">▸</span>
</button>

{#if rootOpen}
  <div bind:this={rootPanelEl} class="ctx-submenu" role="menu" tabindex="-1" aria-label={i18n.t('ctxAddonsLabel')}
    style:left={`${rootPos.x}px`} style:top={`${rootPos.y}px`} onmouseenter={clearTimer}>
    {#if loading}
      <div class="ctx-status" role="status"><span class="ctx-dot" aria-hidden="true"></span><span>{i18n.t('ctxLoadingAddons')}</span></div>
    {:else if error}
      <div class="ctx-status" role="alert">{i18n.t('ctxAddonsError')}</div>
    {:else if items.length === 0}
      <div class="ctx-status">{i18n.t('ctxNoAddons')}</div>
    {:else}
      {@render renderList(items, 0)}
    {/if}
  </div>
  {#each panels as panel, pi (panel.parentId)}
    <div class="ctx-submenu" role="menu" tabindex="-1" aria-label={i18n.t('ctxAddonsSubmenuAria')}
      style:left={`${panel.x}px`} style:top={`${panel.y}px`}>
      {@render renderList(panel.items, pi + 1)}
    </div>
  {/each}
{/if}

<style>
  .ctx-addon-trigger, .ctx-addon-item {
    display: flex; align-items: center; gap: 8px; width: 100%; padding: 5px 9px; border: 0; border-radius: 6px;
    background: transparent; color: inherit; font: inherit; text-align: left; cursor: pointer;
    transition: background var(--dur-fast) var(--ease-orca);
  }
  .ctx-addon-trigger { justify-content: space-between; gap: 18px; }
  .ctx-addon-trigger:hover, .ctx-addon-trigger:focus-visible, .ctx-addon-trigger.open,
  .ctx-addon-item:hover:not(:disabled), .ctx-addon-item:focus-visible:not(:disabled), .ctx-addon-item.open {
    background: var(--accent-tint); outline: none;
  }
  .ctx-addon-item:disabled { opacity: 0.45; cursor: default; }
  .ctx-icon { width: 16px; height: 16px; flex: 0 0 16px; display: grid; place-items: center; }
  .ctx-icon img { width: 16px; height: 16px; object-fit: contain; display: block; }
  .ctx-addon-label { flex: 1 1 auto; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ctx-arrow { color: var(--text-muted); font-size: 11px; margin-left: 6px; }
  .ctx-status { display: flex; align-items: center; gap: 8px; padding: 6px 10px; color: var(--text-muted); font-size: 11px; }
  .ctx-dot { width: 6px; height: 6px; border-radius: 50%; background: var(--accent); animation: ctx-pulse 1s ease-in-out infinite; }
  @keyframes ctx-pulse { 0%, 100% { opacity: 0.35; } 50% { opacity: 1; } }
  .ctx-submenu {
    position: fixed; z-index: 10; min-width: 224px; max-width: min(310px, calc(100vw - 16px)); max-height: min(380px, 60vh);
    overflow-y: auto; overflow-x: hidden; padding: 4px; background: var(--bg-elevated); color: var(--text-primary);
    border: 1px solid var(--border-strong); border-radius: 10px; box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55); font-size: 12px; outline: none;
  }
</style>
