<script lang="ts">
  import { untrack } from 'svelte';
  import {
    extractErrorMessage, previewMediaUrl, readPreview, type FileEntry, type PreviewData,
  } from '../lib/api';
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import { formatDate, formatSize, formatType, joinPath } from '../lib/utils/format';

  let {
    path, entry, i18n, onOpenExternal,
  }: {
    path: string; entry: FileEntry | null; i18n: ReturnType<typeof createI18nStore>;
    onOpenExternal: (entry: FileEntry) => void;
  } = $props();

  let loading = $state(false);
  let error = $state<string | null>(null);
  let data = $state<PreviewData | null>(null);
  let reqSeq = 0;

  async function fetchPreview(fullPath: string) {
    const seq = ++reqSeq;
    loading = true;
    error = null;
    data = null;
    try {
      const res = await readPreview(fullPath);
      if (seq === reqSeq) data = res;
    } catch (err) {
      if (seq === reqSeq) error = extractErrorMessage(err);
    } finally {
      if (seq === reqSeq) loading = false;
    }
  }

  $effect(() => {
    const target = path && entry ? joinPath(path, entry.name) : '';
    untrack(() => {
      if (!target) { reqSeq += 1; loading = false; error = null; data = null; }
      else void fetchPreview(target);
    });
  });

  function metaReasonText(reason: string): string {
    if (reason === 'directory') return i18n.t('previewDirectory');
    if (reason === 'cloud') return i18n.t('previewCloudOnly');
    return i18n.t('previewUnsupported');
  }
</script>

<aside class="preview-pane" aria-label={i18n.t('previewTitle')}>
  <header class="preview-head">
    <span class="section-heading">{i18n.t('previewTitle')}</span>
    {#if entry}<span class="preview-name" title={entry.name}>{entry.name}</span>{/if}
  </header>
  {#if !entry || !path}
    <div class="preview-center"><p class="muted-text">{i18n.t('previewEmpty')}</p></div>
  {:else if loading}
    <div class="preview-center" aria-busy="true"><div class="skeleton-bar"></div><p class="muted-text">{i18n.t('previewLoading')}</p></div>
  {:else if error}
    <div class="preview-center" role="alert">
      <p class="error-text">{i18n.tError(error)}</p>
      <button type="button" class="btn-compact" onclick={() => void fetchPreview(joinPath(path, entry.name))}>{i18n.t('retry')}</button>
    </div>
  {:else if data?.kind === 'media'}
    <div class="preview-media-box">
      {#if data.mediaType === 'image'}
        <img class="preview-img" src={previewMediaUrl(data.path)} alt={entry.name} loading="lazy" />
      {:else if data.mediaType === 'pdf'}
        <iframe class="preview-pdf" src={previewMediaUrl(data.path)} title={entry.name}></iframe>
      {:else if data.mediaType === 'video'}
        <video class="preview-video" controls preload="metadata" src={previewMediaUrl(data.path)}>
          <track kind="captions" />
        </video>
      {:else}
        <audio class="preview-audio" controls preload="metadata" src={previewMediaUrl(data.path)}></audio>
      {/if}
    </div>
  {:else if data?.kind === 'text'}
    <div class="preview-text-meta mono-num">
      {i18n.t(data.truncated ? 'previewTruncated' : 'previewLinesCount', { lines: data.lines })}
    </div>
    <pre class="preview-code"><code>{data.content}</code></pre>
  {:else if data?.kind === 'meta'}
    <div class="preview-center">
      <p class="muted-text">{metaReasonText(data.reason)}</p>
      <button type="button" class="btn-compact" onclick={() => entry && onOpenExternal(entry)}>{i18n.t('previewOpenExternal')}</button>
    </div>
  {/if}
  {#if entry && data}
    <footer class="preview-foot mono-num">
      <span>{formatType(entry, i18n.t('typeFolder'), i18n.t('typeFile'))}</span>
      <span>{entry.isDir ? '' : formatSize(entry.size, false, i18n.intlLocale)}</span>
      <span>{formatDate(entry.modified, i18n.intlLocale)}</span>
    </footer>
  {/if}
</aside>

<style>
  .preview-pane {
    display: flex; flex-direction: column; min-width: 0; min-height: 0;
    background: var(--bg-panel); border-left: 1px solid var(--border-subtle);
  }
  .preview-head {
    display: flex; flex-direction: column; gap: 3px; padding: 10px 12px 8px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .preview-name { font-size: 12.5px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .preview-center {
    flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center;
    gap: 10px; padding: 16px; text-align: center;
  }
  .skeleton-bar { width: 72%; height: 14px; border-radius: 7px; background: var(--bg-surface); }
  .preview-media-box {
    flex: 1; min-height: 0; display: grid; place-items: center; padding: 10px; overflow: auto;
  }
  .preview-img { max-width: 100%; max-height: 100%; object-fit: contain; border-radius: 8px; }
  .preview-pdf { width: 100%; height: 100%; min-height: 240px; border: 0; border-radius: 8px; background: #ffffff; }
  .preview-video { width: 100%; max-height: 100%; border-radius: 8px; background: #000000; }
  .preview-audio { width: 100%; }
  .preview-text-meta { padding: 5px 12px; font-size: 11px; color: var(--text-muted); border-bottom: 1px solid var(--border-subtle); }
  .preview-code {
    flex: 1; min-height: 0; margin: 0; padding: 10px 12px; overflow: auto;
    font-family: var(--font-mono); font-size: 11.5px; line-height: 1.5; white-space: pre-wrap; word-break: break-word;
  }
  .preview-foot {
    display: flex; justify-content: space-between; gap: 8px; padding: 6px 12px;
    border-top: 1px solid var(--border-subtle); font-size: 11px; color: var(--text-muted);
  }
</style>
