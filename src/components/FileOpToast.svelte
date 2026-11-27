<script lang="ts">
  import type { createI18nStore } from '../lib/i18n/index.svelte';
  import type { FileOpTask } from '../lib/stores/fileOps.svelte';

  interface Props {
    tasks: readonly FileOpTask[];
    i18n: ReturnType<typeof createI18nStore>;
    onCancel: (opId: number) => void;
    onDismiss: (opId: number) => void;
  }

  let { tasks, i18n, onCancel, onDismiss }: Props = $props();

  function titleFor(task: FileOpTask): string {
    const count = Math.max(task.totalItems, task.processedItems);
    if (task.phase === 'cancelled') return i18n.t('opCancelled');
    if (task.phase === 'done') {
      if (task.kind === 'delete') return i18n.t('opDoneDeleted', { count });
      if (task.kind === 'recycle') return i18n.t('opDoneRecycled', { count });
      if (task.kind === 'move') return i18n.t('opDoneMoved', { count });
      return i18n.t('opDoneCopied', { count });
    }
    if (task.kind === 'copy' && task.totalItems === 0 && task.phase === 'preparing') return i18n.t('opPasting');
    if (task.kind === 'delete') return i18n.t('opDeleting', { count });
    if (task.kind === 'recycle') return i18n.t('opRecycling', { count });
    if (task.kind === 'move') return i18n.t('opMoving', { count });
    return i18n.t('opCopying', { count });
  }

  function detailFor(task: FileOpTask): string {
    if (task.cancelling) return i18n.t('opCancelling');
    if (task.phase === 'preparing' || task.totalItems === 0) return i18n.t('opPreparing');
    const counts = i18n.t('opProgressCount', { done: Math.min(task.processedItems, task.totalItems), total: task.totalItems });
    return task.currentItem && task.phase === 'running' ? `${counts} · ${task.currentItem}` : counts;
  }
</script>

{#if tasks.length > 0}
  <section class="op-toast-stack" role="status" aria-live="polite" aria-label={i18n.t('opPreparing')}>
    {#each tasks as task (task.opId)}
      {@const indeterminate = (task.phase === 'preparing' || task.totalItems === 0) && task.phase !== 'done' && task.phase !== 'cancelled'}
      <article class="op-toast" class:done={task.phase === 'done'} class:cancelled={task.phase === 'cancelled'}>
        <div class="op-toast-head">
          <span class="op-glyph" aria-hidden="true">
            {#if task.phase === 'done'}✓{:else if task.phase === 'cancelled'}■{:else}<span class="op-spinner"></span>{/if}
          </span>
          <span class="op-title">{titleFor(task)}</span>
          {#if task.phase === 'preparing' || task.phase === 'running'}
            <button type="button" class="op-action-btn" disabled={task.cancelling} aria-label={i18n.t('opCancelAria')} onclick={() => onCancel(task.opId)}>{i18n.t('cancel')}</button>
          {:else}
            <button type="button" class="op-close-btn" aria-label={i18n.t('closeNotice')} onclick={() => onDismiss(task.opId)}>✕</button>
          {/if}
        </div>
        <p class="op-detail">{detailFor(task)}</p>
        <div class="op-track" aria-hidden="true">
          <span class="op-fill" class:indeterminate style={!indeterminate ? `transform: scaleX(${Math.max(0, Math.min(100, task.percent)) / 100})` : undefined}></span>
        </div>
      </article>
    {/each}
  </section>
{/if}

<style>
  .op-toast-stack { position: fixed; right: 14px; bottom: 34px; z-index: 40; width: min(340px, calc(100vw - 28px)); display: flex; flex-direction: column; gap: 8px; }
  .op-toast { padding: 10px 12px; border: 1px solid var(--border-strong); border-radius: 10px; background: var(--bg-chrome); color: var(--text-primary); box-shadow: 0 12px 28px rgba(0, 0, 0, 0.38); display: flex; flex-direction: column; gap: 6px; }
  .op-toast.done { border-color: var(--green); }
  .op-toast-head { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .op-glyph { width: 16px; height: 16px; flex-shrink: 0; display: inline-flex; align-items: center; justify-content: center; font-size: 12px; color: var(--accent-strong); }
  .op-toast.done .op-glyph { color: var(--green-strong); font-weight: 700; }
  .op-toast.cancelled .op-glyph { color: var(--text-muted); font-size: 10px; }
  .op-spinner { width: 12px; height: 12px; border: 2px solid var(--border-strong); border-top-color: var(--accent-strong); border-radius: 50%; animation: op-spin 0.8s linear infinite; }
  .op-title { flex: 1; min-width: 0; font-size: 12px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .op-action-btn, .op-close-btn { border: 1px solid var(--border-subtle); border-radius: 6px; background: var(--bg-surface); color: var(--text-secondary); font-size: 11px; padding: 2px 8px; cursor: pointer; flex-shrink: 0; }
  .op-action-btn:hover:not(:disabled), .op-close-btn:hover { color: var(--text-primary); border-color: var(--border-strong); }
  .op-action-btn:disabled { opacity: 0.45; cursor: default; }
  .op-close-btn { padding: 1px 6px; background: transparent; border-color: transparent; }
  .op-detail { margin: 0; font-size: 11px; font-family: var(--font-mono); color: var(--text-secondary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .op-track { height: 4px; border-radius: 999px; background: var(--bg-surface); overflow: hidden; }
  .op-fill { display: block; width: 100%; height: 100%; border-radius: 999px; background: var(--accent); transform-origin: left center; transition: transform 100ms var(--ease-orca); }
  .op-toast.done .op-fill { background: var(--green); }
  .op-toast.cancelled .op-fill { background: var(--border-muted); }
  .op-fill.indeterminate { width: 42%; animation: op-slide 1.1s ease-in-out infinite; }
  @keyframes op-spin { to { transform: rotate(360deg); } }
  @keyframes op-slide { 0% { transform: translateX(-110%); } 100% { transform: translateX(260%); } }
  @media (prefers-reduced-motion: reduce) { .op-spinner, .op-fill.indeterminate { animation: none; } .op-fill { transition: none; } }
</style>
