<script lang="ts">
  import type { ShellMenuItem } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { ContextMenuActionId, ContextMenuState } from '../lib/stores/fileActions.svelte';
  import { buildContextMenuGroups, type ContextMenuItem } from '../lib/utils/contextMenu';
  import ShellAddonsSection from './ShellAddonsSection.svelte';

  let {
    menu, shellItems = [], shellLoading = false, i18n, onAction, onShellAction, onClose,
  }: {
    menu: ContextMenuState | null; shellItems?: ShellMenuItem[]; shellLoading?: boolean;
    i18n: ReturnType<typeof createI18nStore>; onAction: (id: ContextMenuActionId) => void;
    onShellAction?: (cmdId: number) => void; onClose: () => void;
  } = $props();

  let anchorEl = $state<HTMLSpanElement | undefined>(undefined);
  let menuEl = $state<HTMLDivElement | undefined>(undefined);
  let groups = $derived(menu ? buildContextMenuGroups(menu, (k) => i18n.t(k)) : []);
  let topGroups = $derived(groups.slice(0, -1));
  let metaGroup = $derived(groups.at(-1) ?? []);

  $effect(() => {
    const current = menu;
    const el = menuEl;
    if (!el) return;
    if (!current) {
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
    queueMicrotask(() => el.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus());
  });

  function hideNow() {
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
    if (ev.newState === 'closed' && menu) onClose();
  }

  function handleKeydown(ev: KeyboardEvent) {
    if (!menuEl) return;
    const items = Array.from(menuEl.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'));
    if (items.length === 0) return;
    const idx = items.indexOf(document.activeElement as HTMLButtonElement);
    if (ev.key === 'ArrowDown') {
      ev.preventDefault();
      items[(idx + 1) % items.length].focus();
    } else if (ev.key === 'ArrowUp') {
      ev.preventDefault();
      items[(idx - 1 + items.length) % items.length].focus();
    } else if (ev.key === 'Home') {
      ev.preventDefault();
      items[0].focus();
    } else if (ev.key === 'End') {
      ev.preventDefault();
      items[items.length - 1].focus();
    }
  }
</script>

{#snippet renderAction(item: ContextMenuItem)}
  <button type="button" role="menuitem" class="ctx-item" class:bold={item.bold} class:danger={item.danger}
    onclick={() => handleSelect(item.id)}>
    <span>{item.label}</span>
    {#if item.shortcut}<span class="ctx-hint">{item.shortcut}</span>{/if}
  </button>
{/snippet}

<span bind:this={anchorEl} class="ctx-anchor" aria-hidden="true"
  style:left={`${menu?.x ?? 0}px`} style:top={`${menu?.y ?? 0}px`}></span>
<div bind:this={menuEl} popover="auto" role="menu" tabindex="-1" aria-label={i18n.t('ctxMenuAria')}
  class="ctx-popover" ontoggle={handleToggle} onkeydown={handleKeydown}>
  {#each topGroups as group, gi (gi)}
    {#if gi > 0}<hr class="ctx-sep" />{/if}
    {#each group as item (item.id)}{@render renderAction(item)}{/each}
  {/each}
  {#if shellLoading || shellItems.length > 0}
    <hr class="ctx-sep" />
    <ShellAddonsSection items={shellItems} loading={shellLoading} {i18n} onSelect={handleShellSelect} />
  {/if}
  {#if metaGroup.length > 0}
    <hr class="ctx-sep" />
    {#each metaGroup as item (item.id)}{@render renderAction(item)}{/each}
  {/if}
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
  .ctx-sep { border: none; border-top: 1px solid var(--border-subtle); margin: 4px 6px; }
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
