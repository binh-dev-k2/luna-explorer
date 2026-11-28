<script lang="ts">
  import { onMount } from 'svelte';
  import type { DefaultExplorerState } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import { defaultExplorerStore } from '../lib/stores/defaultExplorer.svelte';

  let { i18n }: { i18n: ReturnType<typeof createI18nStore> } = $props();

  const status = $derived(defaultExplorerStore.status);
  const state = $derived<DefaultExplorerState>(status?.state ?? 'disabled');
  const policyLocked = $derived(state === 'policyDisabled' || state === 'policyEnabled');
  const needsRepair = $derived(state === 'hijacked' || state === 'stalePath');
  const debugBlocked = $derived(Boolean(status?.debugBlocked && state !== 'enabled' && !policyLocked));
  const errorMessage = $derived(
    defaultExplorerStore.rawError !== null ? i18n.tError(defaultExplorerStore.rawError) : null,
  );

  function stateLabel(current: DefaultExplorerState): string {
    switch (current) {
      case 'enabled': return i18n.t('defaultExplorerStateEnabled');
      case 'hijacked': return i18n.t('defaultExplorerStateHijacked');
      case 'stalePath': return i18n.t('defaultExplorerStateStalePath');
      case 'policyDisabled':
      case 'policyEnabled': return i18n.t('defaultExplorerStatePolicyLocked');
      default: return i18n.t('defaultExplorerStateDisabled');
    }
  }

  onMount(() => {
    void defaultExplorerStore.refresh();
  });
</script>

<div class="def-exp">
  <div class="def-exp-title">{i18n.t('windowsSection')}</div>
  {#if defaultExplorerStore.loading && !status}
    <p class="def-exp-note">{i18n.t('defaultExplorerLoading')}</p>
  {:else}
    <p class="def-exp-state" class:active={state === 'enabled'} class:warn={needsRepair} class:locked={policyLocked}>
      {stateLabel(state)}
    </p>
    {#if !policyLocked}
      <button
        type="button"
        class="def-exp-btn"
        class:revert={state === 'enabled'}
        disabled={defaultExplorerStore.busy || debugBlocked}
        onclick={() => void defaultExplorerStore.apply(state !== 'enabled')}
      >
        {state === 'enabled' ? i18n.t('defaultExplorerRevert') : needsRepair ? i18n.t('defaultExplorerRepair') : i18n.t('defaultExplorerEnable')}
      </button>
    {/if}
    {#if debugBlocked}
      <p class="def-exp-warn">{i18n.t('defaultExplorerDebugBlocked')}</p>
    {/if}
    <p class="def-exp-note">{i18n.t('defaultExplorerExceptionsNote')}</p>
    <p class="def-exp-note">{i18n.t('defaultExplorerNote')}</p>
  {/if}
  {#if errorMessage}
    <p class="def-exp-err" role="alert">{errorMessage}</p>
  {/if}
</div>

<style>
  .def-exp { display: flex; flex-direction: column; gap: 6px; max-inline-size: 240px; }
  .def-exp-title { padding: 2px 6px 0; font-size: 10.5px; font-weight: 600; letter-spacing: 0.06em; text-transform: uppercase; color: var(--text-muted); }
  .def-exp-state { margin: 0 6px; font-size: 11.5px; font-weight: 600; color: var(--text-muted); }
  .def-exp-state.active { color: var(--accent-strong); }
  .def-exp-state.warn { color: var(--danger); }
  .def-exp-state.locked { color: var(--text-secondary); }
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
