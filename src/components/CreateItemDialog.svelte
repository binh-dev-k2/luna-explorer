<script lang="ts">
  import { untrack } from 'svelte';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import {
    composeNewItemName,
    FILE_FORMAT_PRESETS,
    hasNameCollision,
    QUICK_FILE_FORMATS,
    suggestUniqueBaseName,
    type CreateItemMode,
  } from '../lib/utils/createItem';

  interface Props {
    mode: CreateItemMode | null;
    existingNames: readonly string[];
    i18n: ReturnType<typeof createI18nStore>;
    onConfirm: (finalName: string) => void;
    onCancel: () => void;
  }

  let { mode, existingNames, i18n, onConfirm, onCancel }: Props = $props();
  let dialogEl: HTMLDialogElement | undefined = $state();
  let inputEl: HTMLInputElement | undefined = $state();
  let name = $state('');
  let selectedExt = $state('.txt');

  const finalName = $derived(mode ? composeNewItemName(mode, name, selectedExt) : '');
  const collision = $derived(Boolean(finalName) && hasNameCollision(finalName, existingNames));
  const title = $derived(mode === 'file' ? i18n.t('newFileTitle') : i18n.t('newFolderTitle'));
  const placeholder = $derived(mode === 'file' ? i18n.t('newFilePlaceholder') : i18n.t('newFolderPlaceholder'));

  $effect(() => {
    const el = dialogEl;
    if (!el) return;
    if (mode && !el.open) {
      const ext = mode === 'file' ? '.txt' : '';
      selectedExt = ext;
      const base = mode === 'file' ? i18n.t('newFileDefault') : i18n.t('newFolderDefault');
      name = untrack(() => suggestUniqueBaseName(mode, base, ext, existingNames));
      el.showModal();
      queueMicrotask(() => { inputEl?.focus(); inputEl?.select(); });
    } else if (!mode && el.open) {
      el.close();
    }
  });

  function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (finalName && !collision) onConfirm(finalName);
  }

  function handleDialogCancel(event: Event) { event.preventDefault(); onCancel(); }
</script>

<dialog bind:this={dialogEl} class="confirm-dialog" aria-labelledby="create-item-title" oncancel={handleDialogCancel}>
  <h1 id="create-item-title" class="dialog-title">{title}</h1>
  <form onsubmit={handleSubmit} class="dialog-form">
    <div class="name-row">
      <label class="visually-hidden" for="create-item-input">{title}</label>
      <input id="create-item-input" bind:this={inputEl} bind:value={name} type="text" class="dialog-input" {placeholder} />
      {#if mode === 'file'}
        <label class="visually-hidden" for="create-item-ext">{i18n.t('fileFormatLabel')}</label>
        <select id="create-item-ext" class="ext-select" bind:value={selectedExt}>
          {#each FILE_FORMAT_PRESETS as preset (preset.ext)}
            <option value={preset.ext}>{preset.label || i18n.t('fileExtCustom')}</option>
          {/each}
        </select>
      {/if}
    </div>
    {#if mode === 'file'}
      <div class="ext-chips" role="group" aria-label={i18n.t('fileFormatLabel')}>
        {#each QUICK_FILE_FORMATS as chip (chip.ext)}
          <button type="button" class="ext-chip" class:active={selectedExt === chip.ext}
            aria-pressed={selectedExt === chip.ext} onclick={() => (selectedExt = chip.ext)}>{chip.ext}</button>
        {/each}
      </div>
    {/if}
    {#if collision}
      <p class="dialog-hint error">{i18n.t('errAlreadyExists', { target: finalName })}</p>
    {:else if mode === 'file' && finalName}
      <p class="dialog-hint">{i18n.t('createPreview', { name: finalName })}</p>
    {/if}
    <div class="dialog-actions">
      <button type="button" class="btn-secondary" onclick={onCancel}>{i18n.t('cancel')}</button>
      <button type="submit" class="btn-primary-pill" disabled={!finalName || collision}>{i18n.t('create')}</button>
    </div>
  </form>
</dialog>

<style>
  dialog.confirm-dialog[open] {
    width: min(440px, 92vw); padding: 20px; border: 1px solid var(--border-strong);
    border-radius: 12px; background: var(--bg-chrome); color: var(--text-primary);
  }
  dialog.confirm-dialog:modal { overscroll-behavior: contain; }
  dialog.confirm-dialog::backdrop { overflow: hidden; overscroll-behavior: contain; background: rgba(0, 0, 0, 0.65); }
  .dialog-title { margin: 0 0 12px; font-size: 15px; font-weight: 600; }
  .dialog-form { display: flex; flex-direction: column; gap: 11px; }
  .name-row { display: flex; gap: 8px; align-items: center; }
  .dialog-input {
    flex: 1; min-width: 0; height: 34px; padding: 0 10px;
    border: 1px solid var(--border-strong); border-radius: 8px;
    background: var(--bg-app); color: var(--text-primary); font-size: 13px;
  }
  .ext-select {
    flex-shrink: 0; max-width: 158px; height: 34px; padding: 0 8px;
    border: 1px solid var(--border-strong); border-radius: 8px;
    background: var(--bg-app); color: var(--text-primary); font-size: 12px; cursor: pointer;
  }
  .dialog-input:focus, .ext-select:focus { outline: 2px solid var(--accent); outline-offset: 1px; border-color: var(--accent); }
  .ext-chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .ext-chip {
    padding: 3px 9px; border: 1px solid var(--border-subtle); border-radius: 999px;
    background: var(--bg-surface); color: var(--text-secondary);
    font-family: var(--font-mono); font-size: 11px; cursor: pointer;
    transition: background var(--dur-fast) var(--ease-orca), border-color var(--dur-fast) var(--ease-orca), color var(--dur-fast) var(--ease-orca);
  }
  .ext-chip:hover { border-color: var(--border-strong); color: var(--text-primary); }
  .ext-chip.active { background: var(--accent-tint); border-color: var(--accent-border); color: var(--accent-strong); font-weight: 600; }
  .dialog-hint { margin: 0; font-size: 11.5px; color: var(--text-muted); font-family: var(--font-mono); overflow-wrap: anywhere; }
  .dialog-hint.error { color: var(--danger); font-family: var(--font-sans); }
  .dialog-actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 2px; }
  .btn-secondary, .btn-primary-pill {
    min-height: 30px; padding: 5px 14px; border-radius: 999px; cursor: pointer; font-size: 12px; font-weight: 600;
    transition: background var(--dur-fast) var(--ease-orca), filter var(--dur-fast) var(--ease-orca);
  }
  .btn-secondary { border: 1px solid var(--border-strong); background: var(--bg-surface); color: var(--text-primary); }
  .btn-secondary:hover { background: var(--bg-elevated); }
  .btn-primary-pill { border: 1px solid var(--accent); background: var(--accent); color: #ffffff; }
  .btn-primary-pill:hover:not(:disabled) { filter: brightness(1.08); }
  .btn-primary-pill:disabled { opacity: 0.45; cursor: default; }
</style>
