<script lang="ts">
  import type { DriveInfo, QuickAccessItem } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { PinnedFolder } from '../lib/stores/pins.svelte';
  import { formatBytesAlways } from '../lib/utils/format';
  import {
    driveUsagePercent,
    formatDriveLabel,
    formatDriveTooltip,
    isActiveDriveLetter,
    isActiveNavPath,
    QUICK_KIND_PATHS,
  } from '../lib/utils/sidebarHelpers';

  type I18nStore = ReturnType<typeof createI18nStore>;

  interface Props {
    drives: DriveInfo[]; drivesLoading: boolean; drivesError: string | null;
    quickAccess: QuickAccessItem[]; quickLoading: boolean; quickError: string | null;
    pinned: PinnedFolder[]; currentPath: string; open: boolean; i18n: I18nStore;
    onSelectPath: (path: string) => void; onToggleSidebar: () => void; onUnpin: (path: string) => void;
    onRetryDrives: () => void; onRetryQuick: () => void;
  }

  let {
    drives, drivesLoading, drivesError, quickAccess, quickLoading, quickError, pinned,
    currentPath, open, i18n, onSelectPath, onToggleSidebar, onUnpin, onRetryDrives, onRetryQuick,
  }: Props = $props();
</script>

<aside class="sidebar" class:collapsed={!open} aria-label={i18n.t('drivesAria')}>
  <section class="nav-section">
    <div class="nav-section-head">
      <h2 class="section-heading">{i18n.t('quickAccessHeading')}</h2>
      <button
        type="button"
        class="sidebar-toggle-btn"
        aria-expanded={open}
        aria-label={open ? i18n.t('collapseSidebar') : i18n.t('expandSidebar')}
        title={open ? i18n.t('collapseSidebar') : i18n.t('expandSidebar')}
        onclick={onToggleSidebar}
      >
        <svg aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round">
          <rect x="2" y="2.5" width="12" height="11" rx="2" />
          <path d={open ? 'M6 2.5v11M11.2 6l-2 2 2 2' : 'M6 2.5v11M9.2 6l2 2-2 2'} />
        </svg>
      </button>
    </div>

    {#if quickLoading && quickAccess.length === 0}
      <div class="nav-state" aria-busy="true"><div class="nav-skeleton"></div><div class="nav-skeleton"></div></div>
    {:else if quickError && quickAccess.length === 0 && pinned.length === 0}
      <div class="nav-state" role="alert">
        <p class="error-text">{quickError}</p>
        <button type="button" class="btn-compact" onclick={onRetryQuick}>{i18n.t('retry')}</button>
      </div>
    {:else if quickAccess.length === 0 && pinned.length === 0}
      <p class="muted-text empty-nav">{i18n.t('noQuickAccess')}</p>
    {:else}
      <ul class="nav-list">
        {#each quickAccess as item (item.id)}
          <li>
            <button type="button" class="nav-row" class:active={isActiveNavPath(currentPath, item.path)}
              title={open ? item.path : `${item.name} (${item.path})`} onclick={() => onSelectPath(item.path)}>
              <svg class="nav-icon" aria-hidden="true" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35">
                <path d={QUICK_KIND_PATHS[item.kind] ?? QUICK_KIND_PATHS.documents} />
              </svg>
              <span class="nav-label">{item.name}</span>
            </button>
          </li>
        {/each}
        {#each pinned as pin (pin.path)}
          <li class="nav-pin-row">
            <button type="button" class="nav-row" class:active={isActiveNavPath(currentPath, pin.path)}
              title={open ? pin.path : `${pin.name} (${pin.path})`} onclick={() => onSelectPath(pin.path)}>
              <svg class="nav-icon pin-accent" aria-hidden="true" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35">
                <path d={QUICK_KIND_PATHS.pin} />
              </svg>
              <span class="nav-label">{pin.name}</span>
            </button>
            <button type="button" class="unpin-btn" aria-label={i18n.t('unpinFolderAria', { name: pin.name })}
              title={i18n.t('unpinFolderAria', { name: pin.name })} onclick={() => onUnpin(pin.path)}>✕</button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <section class="nav-section">
    <h2 class="section-heading">{i18n.t('drivesHeading')}</h2>
    {#if drivesLoading}
      <div class="nav-state" aria-busy="true"><div class="nav-skeleton"></div><div class="nav-skeleton"></div></div>
    {:else if drivesError}
      <div class="nav-state" role="alert">
        <p class="error-text">{drivesError}</p>
        <button type="button" class="btn-compact" onclick={onRetryDrives}>{i18n.t('retry')}</button>
      </div>
    {:else if drives.length === 0}
      <div class="nav-state">
        <p class="muted-text">{i18n.t('noDrives')}</p>
        <button type="button" class="btn-compact" onclick={onRetryDrives}>{i18n.t('refresh')}</button>
      </div>
    {:else}
      <ul class="nav-list">
        {#each drives as drive (drive.letter)}
          {@const pct = driveUsagePercent(drive)}
          <li>
            <button type="button" class="drive-nav-row" class:active={isActiveDriveLetter(currentPath, drive.letter)} title={formatDriveTooltip(drive, i18n)}
              onclick={() => onSelectPath(`${drive.letter}\\`)}>
              <span class="drive-nav-top">
                <svg class="nav-icon" aria-hidden="true" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.45">
                  <rect x="2" y="4" width="12" height="8" rx="2" /><circle cx="11.5" cy="8" r="0.8" fill="currentColor" stroke="none" />
                </svg>
                <span class="drive-letter-short mono-num" aria-hidden="true">{drive.letter}</span>
                <span class="nav-label">{formatDriveLabel(drive)}</span>
                <span class="drive-nav-free mono-num">
                  {drive.total > 0 ? formatBytesAlways(drive.free, i18n.intlLocale) : '—'}
                </span>
              </span>
              {#if drive.total > 0}
                <span class="drive-nav-meter" aria-hidden="true">
                  <span class="drive-nav-fill" class:high={pct >= 90} style="transform: scaleX({pct / 100})"></span>
                </span>
              {/if}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</aside>
