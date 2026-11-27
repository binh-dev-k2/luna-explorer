<script lang="ts">
  import type { DriveInfo } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import { formatBytesAlways } from '../lib/utils/format';
  import { driveUsagePercent, formatDriveLabel, QUICK_KIND_PATHS } from '../lib/utils/sidebarHelpers';

  interface Props {
    drives: readonly DriveInfo[];
    loading: boolean;
    error: string | null;
    i18n: ReturnType<typeof createI18nStore>;
    onOpenDrive: (letter: string) => void;
    onRetry: () => void;
  }

  let { drives, loading, error, i18n, onOpenDrive, onRetry }: Props = $props();
</script>

<section class="home-drives" aria-label={i18n.t('drivesAria')}>
  <div class="home-head">
    <h2 class="home-title">{i18n.t('drivesHeading')}</h2>
    <button type="button" class="home-refresh" onclick={onRetry}>{i18n.t('refresh')}</button>
  </div>

  {#if loading}
    <div class="home-grid" aria-busy="true">
      <div class="home-card home-skel"></div>
      <div class="home-card home-skel"></div>
      <div class="home-card home-skel"></div>
    </div>
  {:else if error}
    <div class="home-state" role="alert">
      <p class="home-err">{error}</p>
      <button type="button" class="home-btn" onclick={onRetry}>{i18n.t('retry')}</button>
    </div>
  {:else if drives.length === 0}
    <div class="home-state">
      <p class="home-muted">{i18n.t('noDrives')}</p>
      <button type="button" class="home-btn" onclick={onRetry}>{i18n.t('refresh')}</button>
    </div>
  {:else}
    <div class="home-grid">
      {#each drives as drive (drive.letter)}
        {@const pct = driveUsagePercent(drive)}
        <button type="button" class="home-card" onclick={() => onOpenDrive(drive.letter)}>
          <div class="card-top">
            <svg class="card-icon" aria-hidden="true" viewBox="0 0 16 16" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.45">
              <path d={QUICK_KIND_PATHS.drive} />
            </svg>
            <span class="card-name">{formatDriveLabel(drive)}</span>
            {#if drive.fsType}<span class="card-fs mono-num">{drive.fsType}</span>{/if}
          </div>
          {#if drive.total > 0}
            <div class="card-meter" aria-hidden="true">
              <span class="card-fill" class:high={pct >= 90} style="transform: scaleX({pct / 100})"></span>
            </div>
            <p class="card-meta mono-num">
              {i18n.t('driveFreeOf', { free: formatBytesAlways(drive.free, i18n.intlLocale), total: formatBytesAlways(drive.total, i18n.intlLocale) })}
            </p>
          {:else}
            <p class="card-meta">{i18n.t('driveNotReady')}</p>
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</section>

<style>
  .home-drives { flex: 1; min-height: 0; overflow: auto; padding: 20px 24px; display: flex; flex-direction: column; gap: 14px; }
  .home-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .home-title { margin: 0; font-size: 13px; font-weight: 600; text-transform: uppercase; letter-spacing: 0.04em; color: var(--text-secondary); }
  .home-refresh, .home-btn { padding: 4px 10px; border-radius: 6px; border: 1px solid var(--border-subtle); background: var(--bg-surface); color: var(--text-secondary); font-size: 12px; cursor: pointer; }
  .home-refresh:hover, .home-btn:hover { color: var(--text-primary); border-color: var(--border-strong); }
  .home-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 12px; }
  .home-card { display: flex; flex-direction: column; gap: 9px; padding: 14px; border-radius: 10px; border: 1px solid var(--border-subtle); background: var(--bg-panel); color: var(--text-primary); text-align: left; cursor: pointer; transition: border-color var(--dur-fast) var(--ease-orca), background var(--dur-fast) var(--ease-orca); }
  .home-card:hover { border-color: var(--accent-border); background: var(--bg-surface); }
  .home-skel { height: 78px; cursor: default; opacity: 0.55; }
  .card-top { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .card-icon { flex-shrink: 0; color: var(--accent); }
  .card-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13px; font-weight: 600; }
  .card-fs { font-size: 10px; padding: 1px 6px; border-radius: 4px; background: var(--bg-chrome); color: var(--text-muted); border: 1px solid var(--border-subtle); }
  .card-meter { height: 5px; border-radius: 999px; background: var(--bg-chrome); overflow: hidden; }
  .card-fill { display: block; width: 100%; height: 100%; transform-origin: left center; background: var(--accent); border-radius: 999px; }
  .card-fill.high { background: var(--danger); }
  .card-meta { margin: 0; font-size: 11px; color: var(--text-secondary); }
  .home-state { display: flex; align-items: center; gap: 12px; padding: 14px; border-radius: 8px; border: 1px solid var(--border-subtle); background: var(--bg-panel); }
  .home-err { margin: 0; font-size: 12px; color: var(--danger); }
  .home-muted { margin: 0; font-size: 12px; color: var(--text-secondary); }
</style>
