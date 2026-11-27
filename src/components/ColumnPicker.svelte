<script lang="ts">
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { ColumnsStore } from '../lib/stores/columns.svelte';
  import type { SettingsStore } from '../lib/stores/settings.svelte';
  import DefaultExplorerControl from './DefaultExplorerControl.svelte';

  type I18nStore = ReturnType<typeof createI18nStore>;

  interface Props {
    columns: ColumnsStore;
    settings?: SettingsStore;
    i18n: I18nStore;
    popoverId?: string;
  }

  let { columns, settings, i18n, popoverId = 'luna-columns-popover' }: Props = $props();
  let triggerEl: HTMLButtonElement | undefined = $state();

  export function toggle() {
    triggerEl?.click();
  }
</script>

<button
  bind:this={triggerEl}
  type="button"
  class="nav-btn"
  popovertarget={popoverId}
  aria-label={i18n.t('columnsMenu')}
  title={i18n.t('columnsMenu')}
>
  <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5">
    <rect x="2" y="3" width="12" height="10" rx="1.8" />
    <path d="M6 3v10M10 3v10" />
  </svg>
</button>
<div id={popoverId} popover="auto" class="col-picker-panel">
  <div class="col-picker-title">{i18n.t('columnsTitle')}</div>
  <div class="col-picker-list">
    {#each columns.defs as col (col.key)}
      <label class="col-picker-item" class:locked={col.locked}>
        <input
          type="checkbox"
          checked={columns.isVisible(col.key)}
          disabled={col.locked}
          onchange={() => columns.toggle(col.key)}
        />
        <span>{i18n.t(col.labelKey)}</span>
      </label>
    {/each}
  </div>
  {#if settings}
    <hr class="col-picker-sep" />
    <div class="col-picker-title">{i18n.t('displaySection')}</div>
    <div class="col-picker-list">
      <label class="col-picker-item">
        <input type="checkbox" checked={settings.showHidden} onchange={() => settings.toggleHidden()} />
        <span>{i18n.t('showHiddenFiles')}</span>
      </label>
      <label class="col-picker-item">
        <input type="checkbox" checked={settings.showExtensions} onchange={() => settings.toggleExtensions()} />
        <span>{i18n.t('showFileExtensions')}</span>
      </label>
    </div>
  {/if}
  <hr class="col-picker-sep" />
  <DefaultExplorerControl {i18n} />
  <hr class="col-picker-sep" />
  <button type="button" class="col-picker-reset" onclick={() => columns.reset()}>
    {i18n.t('columnsReset')}
  </button>
</div>

<style>
  .col-picker-panel[popover] {
    min-inline-size: 196px;
    padding: 8px;
    border: 1px solid var(--border-strong);
    border-radius: 10px;
    background: var(--bg-chrome);
    color: var(--text-primary);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35);
  }
  @supports (position-area: block-end) {
    .col-picker-panel[popover] {
      inset: auto;
      margin: 6px 0 0;
      position-area: block-end span-inline-start;
      position-try-fallbacks: flip-block, flip-inline, flip-block flip-inline;
    }
  }
  .col-picker-title { padding: 2px 6px 6px; font-size: 10.5px; font-weight: 600; letter-spacing: 0.06em; text-transform: uppercase; color: var(--text-muted); }
  .col-picker-list { display: flex; flex-direction: column; gap: 2px; }
  .col-picker-item {
    min-block-size: 28px; padding: 3px 6px; border-radius: 6px; display: flex; align-items: center; gap: 8px;
    font-size: 12.5px; cursor: pointer; color: var(--text-primary);
    transition: background var(--dur-fast) var(--ease-orca);
  }
  .col-picker-item:hover:not(.locked) { background: var(--bg-surface); }
  .col-picker-item.locked { opacity: 0.55; cursor: default; }
  .col-picker-item input { accent-color: var(--accent); margin: 0; }
  .col-picker-sep { border: 0; border-top: 1px solid var(--border-subtle); margin: 6px 0; }
  .col-picker-reset {
    width: 100%; min-block-size: 28px; padding: 4px 8px; border: 1px solid var(--border-subtle); border-radius: 7px;
    background: var(--bg-panel); color: var(--text-secondary); font-size: 12px; font-weight: 500; cursor: pointer;
    transition: background var(--dur-fast) var(--ease-orca), border-color var(--dur-fast) var(--ease-orca), color var(--dur-fast) var(--ease-orca);
  }
  .col-picker-reset:hover { background: var(--bg-surface); border-color: var(--border-strong); color: var(--text-primary); }
</style>
