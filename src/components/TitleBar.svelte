<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { createThemeStore } from '../lib/stores/theme.svelte';

  type I18nStore = ReturnType<typeof createI18nStore>;
  type ThemeStore = ReturnType<typeof createThemeStore>;

  interface Props {
    currentPath: string;
    i18n: I18nStore;
    theme: ThemeStore;
  }

  let { currentPath, i18n, theme }: Props = $props();
  let isMaximized = $state(false);
  const appWindow = getCurrentWindow();

  async function syncMaximized() {
    try { isMaximized = await appWindow.isMaximized(); }
    catch { isMaximized = false; }
  }

  async function toggleMaximize() {
    await appWindow.toggleMaximize();
    await syncMaximized();
  }
</script>

<header class="titlebar">
  <div class="drag-region" role="presentation" data-tauri-drag-region ondblclick={toggleMaximize}>
    <svg class="brand-icon" aria-hidden="true" viewBox="0 0 24 24" width="16" height="16">
      <path fill="currentColor" d="M15.5 3.5a8.5 8.5 0 1 0 5 15.37A7.2 7.2 0 0 1 11 6.3a7.2 7.2 0 0 1 4.5-2.8Z" />
    </svg>
    <span class="app-title">{i18n.t('appTitle')}</span>
    {#if currentPath}
      <span class="title-sep" aria-hidden="true">/</span>
      <span class="title-path mono-num">{currentPath}</span>
    {/if}
  </div>

  <div class="title-actions">
    <button
      type="button" class="icon-btn"
      aria-label={theme.mode === 'dark' ? i18n.t('toggleThemeLight') : i18n.t('toggleThemeDark')}
      title={theme.mode === 'dark' ? i18n.t('toggleThemeLight') : i18n.t('toggleThemeDark')}
      onclick={() => theme.toggle()}
    >
      {#if theme.mode === 'dark'}
        <svg aria-hidden="true" viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8">
          <circle cx="12" cy="12" r="4" /><path d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32 1.41 1.41M2 12h2m16 0h2M4.93 19.07l1.41-1.41m11.32-11.32 1.41-1.41" />
        </svg>
      {:else}
        <svg aria-hidden="true" viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8">
          <path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
        </svg>
      {/if}
    </button>

    <button
      type="button" class="lang-pill"
      aria-label={i18n.t('switchLanguage')} title={i18n.t('switchLanguage')}
      onclick={() => i18n.toggleLocale()}
    >
      <svg aria-hidden="true" viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.8">
        <circle cx="12" cy="12" r="9" /><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18" />
      </svg>
      <span>{i18n.locale.toUpperCase()}</span>
    </button>
  </div>

  <div class="window-controls">
    <button type="button" class="win-btn" aria-label={i18n.t('winMinimize')} onclick={() => appWindow.minimize()}>─</button>
    <button type="button" class="win-btn" aria-label={isMaximized ? i18n.t('winRestore') : i18n.t('winMaximize')} onclick={toggleMaximize}>
      {isMaximized ? '❐' : '□'}
    </button>
    <button type="button" class="win-btn win-close" aria-label={i18n.t('winClose')} onclick={() => appWindow.close()}>✕</button>
  </div>
</header>

<style>
  .titlebar {
    container: titlebar / inline-size;
    display: flex; align-items: stretch; justify-content: space-between; min-block-size: 36px;
    background: var(--bg-chrome); border-bottom: 1px solid var(--border-subtle); user-select: none;
  }
  .drag-region { flex: 1; display: flex; align-items: center; gap: 8px; padding-left: 12px; min-width: 0; }
  .brand-icon { color: var(--accent); flex-shrink: 0; }
  .app-title { font-weight: 600; font-size: 12.5px; letter-spacing: -0.01em; white-space: nowrap; }
  .title-sep, .title-path {
    color: var(--text-muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .title-actions { display: flex; align-items: center; gap: 6px; padding-right: 8px; flex-shrink: 0; }
  .icon-btn {
    min-inline-size: 26px; min-block-size: 26px; border: 0; border-radius: 6px; background: transparent;
    color: var(--text-secondary); display: inline-flex; align-items: center; justify-content: center; cursor: pointer;
    transition: background var(--dur-fast) var(--ease-orca), color var(--dur-fast) var(--ease-orca);
  }
  .icon-btn:hover { background: var(--bg-surface); color: var(--text-primary); }
  .lang-pill {
    min-inline-size: 26px; min-block-size: 26px; padding: 0 9px; border: 1px solid var(--border-subtle); border-radius: 999px;
    background: var(--bg-panel); color: var(--text-secondary); font-size: 11px; font-weight: 600;
    display: inline-flex; align-items: center; gap: 5px; cursor: pointer;
    transition: background var(--dur-fast) var(--ease-orca), border-color var(--dur-fast) var(--ease-orca), color var(--dur-fast) var(--ease-orca);
  }
  .lang-pill:hover { background: var(--bg-surface); border-color: var(--border-strong); color: var(--text-primary); }
  .window-controls { display: flex; align-items: stretch; flex-shrink: 0; }
  .win-btn {
    width: 44px; min-block-size: 35px; border: 0; background: transparent; color: var(--text-secondary); cursor: pointer; font-size: 12px;
    transition: background var(--dur-fast) var(--ease-orca), color var(--dur-fast) var(--ease-orca);
  }
  .win-btn:hover { background: var(--bg-surface); color: var(--text-primary); }
  .win-close:hover { background: var(--danger); color: #ffffff; }

  @container titlebar (max-width: 560px) {
    .title-sep, .title-path { display: none; }
    .win-btn { width: 38px; }
  }

  @container titlebar (max-width: 400px) {
    .app-title { display: none; }
    .drag-region { padding-left: 8px; }
  }
</style>
