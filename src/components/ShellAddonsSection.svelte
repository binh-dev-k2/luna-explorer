<script lang="ts">
  import type { ShellMenuItem } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import {
    clampFlyoutToRect, handleMenuArrowNav, partitionShellItems, placeFlyoutBeside, type FlyoutPos,
  } from '../lib/utils/contextMenu';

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
  let activePromotedId = $state<number | null>(null);
  let promotedAnchorEl: HTMLButtonElement | undefined;
  let hoverTimer: ReturnType<typeof setTimeout> | null = null;

  const partitioned = $derived(partitionShellItems(items));
  const showAddonsTrigger = $derived(
    loading || error || partitioned.remaining.length > 0 || partitioned.promoted.length === 0,
  );

  function clearTimer() { if (hoverTimer !== null) { clearTimeout(hoverTimer); hoverTimer = null; } }
  export function close() {
    clearTimer();
    rootOpen = false;
    panels = [];
    activePromotedId = null;
    promotedAnchorEl = undefined;
  }
  $effect(() => { void menuId; close(); return () => clearTimer(); });
  $effect(() => { void items; panels = []; activePromotedId = null; promotedAnchorEl = undefined; });
  $effect(() => {
    if (!rootOpen || !rootPanelEl) return;
    void partitioned.remaining; void loading; void error;
    const next = clampFlyoutToRect(rootPos, rootPanelEl.getBoundingClientRect());
    if (next) rootPos = next;
  });

  function openRoot(focusFirst = false) {
    clearTimer();
    activePromotedId = null;
    promotedAnchorEl = undefined;
    panels = [];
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

  function openPromotedSubmenu(item: ShellMenuItem, el: HTMLButtonElement, focusFirst = false) {
    clearTimer();
    rootOpen = false;
    if (item.children.length === 0) {
      panels = [];
      activePromotedId = null;
      promotedAnchorEl = undefined;
      return;
    }
    const pos = placeFlyoutBeside(el.getBoundingClientRect(), 224, Math.min(340, item.children.length * 28 + 12));
    activePromotedId = item.id;
    promotedAnchorEl = el;
    panels = [{ parentId: item.id, items: item.children, x: pos.x, y: pos.y }];
    if (focusFirst) {
      queueMicrotask(() => {
        el.parentElement?.querySelector<HTMLButtonElement>(`[data-panel-parent="${item.id}"] [role="menuitem"]:not(:disabled)`)?.focus();
      });
    }
  }

  function schedulePromotedSubmenu(item: ShellMenuItem, el: HTMLButtonElement) {
    clearTimer();
    if (item.children.length === 0) {
      rootOpen = false;
      panels = [];
      activePromotedId = null;
      promotedAnchorEl = undefined;
      return;
    }
    if (!rootOpen && activePromotedId === item.id) return;
    if (rootOpen || panels.length > 0) {
      openPromotedSubmenu(item, el, false);
      return;
    }
    hoverTimer = setTimeout(() => openPromotedSubmenu(item, el, false), 80);
  }

  function openSubmenu(level: number, item: ShellMenuItem, el: HTMLElement, focusFirst = false) {
    if (item.children.length === 0) { panels = panels.slice(0, level); return; }
    const pos = placeFlyoutBeside(el.getBoundingClientRect(), 224, Math.min(340, item.children.length * 28 + 12));
    panels = [...panels.slice(0, level), { parentId: item.id, items: item.children, x: pos.x, y: pos.y }];
    if (focusFirst) {
      queueMicrotask(() => {
        el.closest('.ctx-submenu')?.parentElement
          ?.querySelector<HTMLButtonElement>(`[data-panel-parent="${item.id}"] [role="menuitem"]:not(:disabled)`)
          ?.focus();
      });
    }
  }

  function handleTriggerKey(ev: KeyboardEvent) {
    if (ev.key === 'ArrowRight' || ev.key === 'Enter' || ev.key === ' ') {
      ev.preventDefault(); ev.stopPropagation(); openRoot(true);
    }
  }

  function handlePromotedKey(ev: KeyboardEvent, item: ShellMenuItem) {
    if (item.children.length > 0 && (ev.key === 'ArrowRight' || ev.key === 'Enter' || ev.key === ' ')) {
      ev.preventDefault(); ev.stopPropagation();
      openPromotedSubmenu(item, ev.currentTarget as HTMLButtonElement, true);
    }
  }

  function handleSubKey(ev: KeyboardEvent, level: number, item: ShellMenuItem) {
    const btn = ev.currentTarget as HTMLButtonElement;
    const container = btn.closest<HTMLElement>('.ctx-submenu');
    const list = container ? Array.from(container.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)')) : [];
    if (handleMenuArrowNav(ev, list, btn)) { ev.stopPropagation(); return; }
    if (ev.key === 'ArrowRight' && item.children.length > 0) {
      ev.preventDefault(); ev.stopPropagation(); openSubmenu(level, item, btn, true);
    } else if (ev.key === 'ArrowLeft') {
      ev.preventDefault(); ev.stopPropagation();
      if (level === 0) {
        close();
        triggerEl?.focus();
      } else if (level === 1 && !rootOpen) {
        panels = [];
        activePromotedId = null;
        promotedAnchorEl?.focus();
      } else {
        const closedParentId = panels[level - 1]?.parentId;
        panels = panels.slice(0, level - 1);
        queueMicrotask(() => {
          const parentHost = level === 1
            ? rootPanelEl
            : container?.parentElement?.querySelector<HTMLElement>(`[data-panel-parent="${panels[level - 2]?.parentId}"]`);
          parentHost?.querySelector<HTMLButtonElement>(`.ctx-addon-item[data-item-id="${closedParentId}"]`)?.focus();
        });
      }
    }
  }
</script>

{#snippet renderList(list: ShellMenuItem[], level: number)}
  {#each list as item, idx (`${level}-${item.id}-${idx}`)}
    {#if item.separator}
      <div class="ctx-sep" role="separator"></div>
    {:else}
      {@const hasChildren = item.children.length > 0}
      {@const expanded = panels[level]?.parentId === item.id}
      <button type="button" role="menuitem" class="ctx-addon-item" class:open={expanded}
        data-item-id={item.id}
        disabled={item.disabled} aria-haspopup={hasChildren ? 'menu' : undefined}
        aria-expanded={hasChildren ? expanded : undefined}
        onmouseenter={(e) => openSubmenu(level, item, e.currentTarget)}
        onfocus={() => !hasChildren && (panels = panels.slice(0, level))}
        onkeydown={(e) => handleSubKey(e, level, item)}
        onclick={(e) => hasChildren ? openSubmenu(level, item, e.currentTarget, true) : !item.disabled && onSelect(item.id)}>
        <span class="ctx-icon">{#if item.icon}<img src={item.icon} alt="" />{/if}</span>
        <span class="ctx-addon-label">{item.label}</span>
        {#if hasChildren}<span class="ctx-arrow" aria-hidden="true">▸</span>{/if}
      </button>
    {/if}
  {/each}
{/snippet}

{#if partitioned.promoted.length > 0 || showAddonsTrigger}
  <div class="ctx-sep" role="separator"></div>
{/if}

{#each partitioned.promoted as item, idx (`promoted-${item.id}-${idx}`)}
  {@const hasChildren = item.children.length > 0}
  {@const expanded = !rootOpen && activePromotedId === item.id}
  <button type="button" role="menuitem" class="ctx-addon-item ctx-promoted-item" class:open={expanded}
    aria-haspopup={hasChildren ? 'menu' : undefined} aria-expanded={hasChildren ? expanded : undefined}
    onmouseenter={(e) => schedulePromotedSubmenu(item, e.currentTarget)}
    onmouseleave={clearTimer}
    onkeydown={(e) => handlePromotedKey(e, item)}
    onclick={(e) => hasChildren ? openPromotedSubmenu(item, e.currentTarget, true) : onSelect(item.id)}>
    <span class="ctx-icon">{#if item.icon}<img src={item.icon} alt="" />{/if}</span>
    <span class="ctx-addon-label">{item.label}</span>
    {#if hasChildren}<span class="ctx-arrow" aria-hidden="true">▸</span>{/if}
  </button>
{/each}

{#if showAddonsTrigger}
  <button bind:this={triggerEl} type="button" role="menuitem" class="ctx-addon-trigger" class:open={rootOpen}
    aria-haspopup="menu" aria-expanded={rootOpen}
    onmouseenter={scheduleOpenRoot} onmouseleave={clearTimer}
    onkeydown={handleTriggerKey} onclick={() => openRoot(true)}>
    <span>{i18n.t('ctxAddonsLabel')}</span>
    <span class="ctx-arrow" aria-hidden="true">▸</span>
  </button>
{/if}

<div class="ctx-sep" role="separator"></div>

{#if rootOpen}
  <div bind:this={rootPanelEl} class="ctx-submenu" role="menu" tabindex="-1" aria-label={i18n.t('ctxAddonsLabel')}
    style:left={`${rootPos.x}px`} style:top={`${rootPos.y}px`} onmouseenter={clearTimer}>
    {#if loading}
      <div class="ctx-status" role="status"><span class="ctx-dot" aria-hidden="true"></span><span>{i18n.t('ctxLoadingAddons')}</span></div>
    {:else if error}
      <div class="ctx-status" role="alert">{i18n.t('ctxAddonsError')}</div>
    {:else if partitioned.remaining.length === 0}
      <div class="ctx-status">{i18n.t('ctxNoAddons')}</div>
    {:else}
      {@render renderList(partitioned.remaining, 0)}
    {/if}
  </div>
{/if}

{#each panels as panel, pi (panel.parentId)}
  <div class="ctx-submenu" role="menu" tabindex="-1" aria-label={i18n.t('ctxAddonsSubmenuAria')}
    data-panel-parent={panel.parentId} style:left={`${panel.x}px`} style:top={`${panel.y}px`}>
    {@render renderList(panel.items, pi + 1)}
  </div>
{/each}

<style>
  .ctx-sep { height: 1px; margin: 4px 6px; background: var(--border-subtle); }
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
