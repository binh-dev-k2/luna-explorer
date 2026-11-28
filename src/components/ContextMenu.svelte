<script lang="ts">
  import type { ShellMenuItem } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { ContextMenuActionId, ContextMenuState } from '../lib/stores/fileActions.svelte';
  import { buildContextMenuGroups, handleMenuArrowNav, type ContextMenuItem } from '../lib/utils/contextMenu';
  import ShellAddonsSection from './ShellAddonsSection.svelte';

  let {
    menu, shellItems = [], shellLoading = false, shellError = false, i18n,
    onAction, onRequestShellAddons, onShellAction, onClose,
  }: {
    menu: ContextMenuState | null; shellItems?: ShellMenuItem[]; shellLoading?: boolean; shellError?: boolean;
    i18n: ReturnType<typeof createI18nStore>; onAction: (id: ContextMenuActionId) => void;
    onRequestShellAddons?: () => void; onShellAction?: (cmdId: number) => void; onClose: () => void;
  } = $props();

  let anchorEl = $state<HTMLSpanElement | undefined>(undefined);
  let menuEl = $state<HTMLDivElement | undefined>(undefined);
  let addonsRef = $state<{ close(): void } | undefined>(undefined);
  let groups = $derived(menu ? buildContextMenuGroups(menu, (k) => i18n.t(k)) : []);
  let topItems = $derived(groups.slice(0, -1).flat());
  let metaGroup = $derived(groups.at(-1) ?? []);

  $effect(() => {
    const current = menu;
    const el = menuEl;
    void shellItems.length;
    if (!el) return;
    if (!current) {
      addonsRef?.close();
      if (el.matches?.(':popover-open')) el.hidePopover?.();
      return;
    }
    if (!el.matches?.(':popover-open')) {
      try {
        (el as HTMLElement & { showPopover(o?: { source?: HTMLElement }): void }).showPopover?.({ source: anchorEl });
      } catch {
        el.showPopover?.();
      }
    }
    if (!globalThis.CSS?.supports?.('position-area: block-end')) {
      const rect = el.getBoundingClientRect();
      el.style.margin = '0';
      el.style.inset = 'auto';
      el.style.left = `${Math.max(8, Math.min(current.x, window.innerWidth - rect.width - 8))}px`;
      el.style.top = `${Math.max(8, Math.min(current.y, window.innerHeight - rect.height - 8))}px`;
    } else {
      el.style.left = '';
      el.style.top = '';
    }
    queueMicrotask(() => el.querySelector<HTMLButtonElement>(':scope > [role="menuitem"]')?.focus());
  });

  function hideNow() {
    addonsRef?.close();
    if (menuEl?.matches?.(':popover-open')) menuEl.hidePopover?.();
  }

  function handleSelect(id: ContextMenuActionId) {
    hideNow();
    onAction(id);
    onClose();
  }

  function handleShellSelect(cmdId: number) {
    hideNow();
    onShellAction?.(cmdId);
  }

  function handleToggle(ev: ToggleEvent) {
    if (ev.newState === 'closed' && menu) {
      addonsRef?.close();
      onClose();
    }
  }

  function handleKeydown(ev: KeyboardEvent) {
    if (!menuEl) return;
    const items = Array.from(menuEl.querySelectorAll<HTMLButtonElement>(':scope > [role="menuitem"]'));
    handleMenuArrowNav(ev, items, document.activeElement as HTMLButtonElement | null);
  }
</script>

{#snippet renderAction(item: ContextMenuItem)}
  <button type="button" role="menuitem" class="ctx-item" class:bold={item.bold} class:danger={item.danger}
    onmouseenter={() => addonsRef?.close()} onclick={() => handleSelect(item.id)}>
    <span>{item.label}</span>
    {#if item.shortcut}<span class="ctx-hint">{item.shortcut}</span>{/if}
  </button>
{/snippet}

<span bind:this={anchorEl} class="ctx-anchor" aria-hidden="true"
  style:left={`${menu?.x ?? 0}px`} style:top={`${menu?.y ?? 0}px`}></span>
<div bind:this={menuEl} popover="auto" role="menu" tabindex="-1" aria-label={i18n.t('ctxMenuAria')}
  class="ctx-popover" ontoggle={handleToggle} onkeydown={handleKeydown}>
  {#each topItems as item (item.id)}{@render renderAction(item)}{/each}
  {#if menu}
    <ShellAddonsSection bind:this={addonsRef} menuId={menu.id} items={shellItems}
      loading={shellLoading} error={shellError} {i18n}
      onRequestLoad={onRequestShellAddons} onSelect={handleShellSelect} />
  {/if}
  {#each metaGroup as item (item.id)}{@render renderAction(item)}{/each}
</div>

<style>
  .ctx-anchor { position: fixed; width: 0; height: 0; pointer-events: none; anchor-name: --ctx-menu-anchor; }
  .ctx-popover[popover] {
    position: fixed; min-width: 224px; max-width: min(320px, calc(100vw - 16px)); padding: 4px;
    background: var(--bg-elevated); color: var(--text-primary);
    border: 1px solid var(--border-strong); border-radius: 10px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.52); font-size: 12px; outline: none;
  }
  @supports (position-area: block-end) {
    .ctx-popover[popover] {
      position-anchor: --ctx-menu-anchor; position-area: block-end span-inline-end;
      position-try-fallbacks: flip-block, flip-inline, flip-block flip-inline;
      position-visibility: anchors-visible; inset: auto; margin: 2px 0 0;
    }
  }
  .ctx-item {
    display: flex; align-items: center; justify-content: space-between; gap: 18px; width: 100%;
    padding: 5px 9px; border: 0; border-radius: 6px; background: transparent;
    color: inherit; font: inherit; text-align: left; cursor: pointer;
    transition: background var(--dur-fast) var(--ease-orca);
  }
  .ctx-item:hover, .ctx-item:focus-visible { background: var(--accent-tint); outline: none; }
  .ctx-item.bold { font-weight: 600; }
  .ctx-item.danger { color: var(--danger); }
  .ctx-item.danger:hover, .ctx-item.danger:focus-visible { background: var(--danger-tint); }
  .ctx-hint { color: var(--text-muted); font-size: 11px; font-family: var(--font-mono); }
</style>
