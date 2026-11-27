<script lang="ts">
  import { onMount } from 'svelte';
  import {
    getDefaultExplorerStatus,
    setDefaultExplorer,
    type DefaultExplorerStatus,
  } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';

  let { i18n }: { i18n: ReturnType<typeof createI18nStore> } = $props();

  let status = $state<DefaultExplorerStatus | null>(null);
  let loading = $state(true);
  let busy = $state(false);
  let rawError = $state<unknown>(null);

  const errorMessage = $derived(rawError !== null ? i18n.tError(rawError) : null);
  const enabled = $derived(status?.enabled ?? false);
  const enableBlocked = $derived(Boolean(status?.debugBlocked && !enabled));

  onMount(async () => {
    try {
      status = await getDefaultExplorerStatus();
    } catch (err) {
      rawError = err;
    } finally {
      loading = false;
    }
  });

  async function toggleDefault() {
    if (loading || busy || enableBlocked) return;
    busy = true;
    rawError = null;
    try {
      status = await setDefaultExplorer(!enabled);
    } catch (err) {
      rawError = err;
    } finally {
      busy = false;
    }
  }
</script>

<div class="def-exp">
  <div class="def-exp-title">{i18n.t('windowsSection')}</div>
  {#if loading}
    <p class="def-exp-note">{i18n.t('defaultExplorerLoading')}</p>
  {:else}
    {#if enabled}
      <p class="def-exp-active">{i18n.t('defaultExplorerActive')}</p>
    {:else if status?.stalePathDetected}
      <p class="def-exp-warn">{i18n.t('defaultExplorerStale')}</p>
    {/if}
    <button
      type="button"
      class="def-exp-btn"
      class:revert={enabled}
      disabled={busy || enableBlocked}
      onclick={toggleDefault}
    >
      {enabled ? i18n.t('defaultExplorerRevert') : i18n.t('defaultExplorerEnable')}
    </button>
    {#if enableBlocked}
      <p class="def-exp-warn">{i18n.t('defaultExplorerDebugBlocked')}</p>
    {/if}
    <p class="def-exp-note">{i18n.t('defaultExplorerNote')}</p>
  {/if}
  {#if errorMessage}
    <p class="def-exp-err" role="alert">{errorMessage}</p>
  {/if}
</div>

<style>
  .def-exp { display: flex; flex-direction: column; gap: 6px; max-inline-size: 230px; }
  .def-exp-title {
    padding: 2px 6px 0; font-size: 10.5px; font-weight: 600;
    letter-spacing: 0.06em; text-transform: uppercase; color: var(--text-muted);
  }
  .def-exp-active { margin: 0 6px; font-size: 11.5px; font-weight: 600; color: var(--accent-strong); }
  .def-exp-warn { margin: 0 6px; font-size: 11px; color: var(--text-secondary); }
  .def-exp-btn {
    width: 100%; min-block-size: 28px; padding: 4px 8px; border: 1px solid var(--border-subtle);
    border-radius: 7px; background: var(--accent-tint); color: var(--text-primary);
    font-size: 12px; font-weight: 500; cursor: pointer;
    transition: background var(--dur-fast) var(--ease-orca), border-color var(--dur-fast) var(--ease-orca);
  }
  .def-exp-btn.revert { background: var(--bg-panel); color: var(--text-secondary); }
  .def-exp-btn:hover:not(:disabled) { border-color: var(--border-strong); }
  .def-exp-btn:disabled { opacity: 0.5; cursor: not-allowed; }
  .def-exp-note { margin: 0 6px; font-size: 10.5px; line-height: 1.35; color: var(--text-muted); }
  .def-exp-err { margin: 0 6px; font-size: 11px; color: var(--danger); }
</style>
