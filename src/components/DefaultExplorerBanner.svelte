<script lang="ts">
  import { onMount } from 'svelte';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import { defaultExplorerStore } from '../lib/stores/defaultExplorer.svelte';
  import type { SettingsStore } from '../lib/stores/settings.svelte';
  import { shouldShowDefaultExplorerBanner } from '../lib/utils/defaultExplorerBanner';

  interface Props {
    settings: SettingsStore;
    i18n: ReturnType<typeof createI18nStore>;
  }

  let { settings, i18n }: Props = $props();

  const visible = $derived(shouldShowDefaultExplorerBanner(defaultExplorerStore.status, settings));
  const errMsg = $derived(
    defaultExplorerStore.rawError !== null ? i18n.tError(defaultExplorerStore.rawError) : null,
  );

  onMount(() => {
    void defaultExplorerStore.refresh();
  });
</script>

{#if visible}
  <section class="def-banner" aria-label={i18n.t('defaultExplorerBannerText')}>
    <span class="def-banner-msg">{i18n.t('defaultExplorerBannerText')}</span>
    <div class="def-banner-actions">
      <button type="button" class="def-banner-btn primary" disabled={defaultExplorerStore.busy} onclick={() => void defaultExplorerStore.apply(true)}>
        {i18n.t('defaultExplorerBannerEnable')}
      </button>
      <button type="button" class="def-banner-btn" disabled={defaultExplorerStore.busy} onclick={() => settings.snoozeDefaultExplorerPrompt()}>
        {i18n.t('defaultExplorerBannerLater')}
      </button>
      <button type="button" class="def-banner-btn" disabled={defaultExplorerStore.busy} onclick={() => settings.dismissDefaultExplorerPrompt()}>
        {i18n.t('defaultExplorerBannerNever')}
      </button>
    </div>
    {#if errMsg}
      <p class="def-banner-err" role="alert">{errMsg}</p>
    {/if}
  </section>
{/if}

<style>
  .def-banner {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 12px;
    padding: 8px 14px; border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chrome); color: var(--text-primary);
  }
  .def-banner-msg { font-size: 12.5px; font-weight: 500; }
  .def-banner-actions { display: flex; align-items: center; gap: 6px; }
  .def-banner-btn {
    min-block-size: 26px; padding: 2px 10px; border-radius: 6px; font-size: 12px; cursor: pointer;
    border: 1px solid var(--border-subtle); background: var(--bg-surface); color: var(--text-secondary);
    transition: border-color var(--dur-fast) var(--ease-orca), color var(--dur-fast) var(--ease-orca);
  }
  .def-banner-btn:hover:not(:disabled) { color: var(--text-primary); border-color: var(--border-strong); }
  .def-banner-btn.primary { background: var(--accent-tint); border-color: var(--accent-border); color: var(--text-primary); font-weight: 600; }
  .def-banner-btn:disabled { opacity: 0.5; cursor: not-allowed; }
  .def-banner-err { width: 100%; margin: 0; font-size: 11px; color: var(--danger); }
</style>
