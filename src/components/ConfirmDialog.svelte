<script lang="ts">
  interface Props {
    open: boolean;
    title: string;
    message: string;
    cancelText: string;
    confirmText: string;
    onConfirm: () => void;
    onCancel: () => void;
  }

  let { open, title, message, cancelText, confirmText, onConfirm, onCancel }: Props = $props();
  let dialogEl: HTMLDialogElement | undefined = $state();
  let cancelBtnEl: HTMLButtonElement | undefined = $state();

  $effect(() => {
    const el = dialogEl;
    if (!el) return;
    if (open && !el.open) {
      el.showModal();
      cancelBtnEl?.focus();
    } else if (!open && el.open) {
      el.close();
    }
  });

  function handleClose() {
    if (!dialogEl) return;
    const choice = dialogEl.returnValue;
    dialogEl.returnValue = '';
    if (choice === 'confirm') onConfirm();
    else onCancel();
  }
</script>

<dialog bind:this={dialogEl} class="confirm-dialog" aria-labelledby="confirm-dialog-title" onclose={handleClose}>
  <h1 id="confirm-dialog-title" class="dialog-title">{title}</h1>
  <p class="dialog-body">{message}</p>
  <form method="dialog" class="dialog-actions">
    <button bind:this={cancelBtnEl} type="submit" value="cancel" class="btn-secondary">{cancelText}</button>
    <button type="submit" value="confirm" class="btn-danger">{confirmText}</button>
  </form>
</dialog>

<style>
  dialog.confirm-dialog[open] {
    width: min(420px, 90vw);
    padding: 20px;
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    background: var(--bg-chrome);
    color: var(--text-primary);
  }
  dialog.confirm-dialog:modal { overscroll-behavior: contain; }
  dialog.confirm-dialog::backdrop { overflow: hidden; overscroll-behavior: contain; background: rgba(0, 0, 0, 0.65); }
  .dialog-title { margin: 0 0 8px; font-size: 15px; font-weight: 600; }
  .dialog-body { margin: 0 0 18px; color: var(--text-secondary); line-height: 1.5; }
  .dialog-actions { display: flex; justify-content: flex-end; gap: 8px; }
  .btn-secondary,
  .btn-danger {
    min-height: 30px; padding: 5px 14px; border-radius: 999px; cursor: pointer; font-size: 12px; font-weight: 600;
    transition: background var(--dur-fast) var(--ease-orca), filter var(--dur-fast) var(--ease-orca);
  }
  .btn-secondary { border: 1px solid var(--border-strong); background: var(--bg-surface); color: var(--text-primary); }
  .btn-secondary:hover { background: var(--bg-elevated); }
  .btn-danger { border: 1px solid var(--danger); background: var(--danger); color: #ffffff; }
  .btn-danger:hover { filter: brightness(1.08); }
</style>
