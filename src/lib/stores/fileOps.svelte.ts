import type { FileOpKind } from '../api';
import { cancelFileOp, type FileOpPhase, type FileOpProgressEvent } from '../apiOps';

export interface FileOpTask {
  opId: number;
  kind: FileOpKind;
  phase: FileOpPhase;
  totalItems: number;
  processedItems: number;
  percent: number;
  currentItem: string | null;
  cancelling: boolean;
  pendingPaths: readonly string[];
}

const DONE_DISMISS_MS = 2600;
const CANCEL_DISMISS_MS = 2200;

/** Tracks in-flight bulk file operations, optimistic pending rows, and auto-dismissing toasts. */
export function createFileOpsStore(cancelFn: (opId: number) => Promise<void> = cancelFileOp) {
  let tasks = $state<FileOpTask[]>([]);
  let nextOpId = 0;
  const timers = new Map<number, ReturnType<typeof setTimeout>>();

  const pendingPaths = $derived.by(() => {
    const paths = new Set<string>();
    for (const task of tasks) {
      for (const p of task.pendingPaths) paths.add(p.toLowerCase());
    }
    return paths;
  });

  function clearTimer(opId: number): void {
    const timer = timers.get(opId);
    if (timer !== undefined) {
      clearTimeout(timer);
      timers.delete(opId);
    }
  }

  function scheduleDismiss(opId: number, delayMs: number): void {
    clearTimer(opId);
    timers.set(
      opId,
      setTimeout(() => {
        timers.delete(opId);
        tasks = tasks.filter((t) => t.opId !== opId);
      }, delayMs),
    );
  }

  function updateTask(opId: number, updater: (prev: FileOpTask) => FileOpTask): void {
    let found = false;
    const next = tasks.map((t) => {
      if (t.opId !== opId) return t;
      found = true;
      return updater(t);
    });
    if (found) tasks = next;
  }

  return {
    get tasks(): readonly FileOpTask[] {
      return tasks;
    },
    get pendingPaths(): ReadonlySet<string> {
      return pendingPaths;
    },
    begin(kind: FileOpKind, totalItems: number, pendingItemPaths: readonly string[] = []): number {
      const opId = ++nextOpId;
      tasks = [
        ...tasks,
        {
          opId,
          kind,
          phase: 'preparing',
          totalItems,
          processedItems: 0,
          percent: 0,
          currentItem: null,
          cancelling: false,
          pendingPaths: [...pendingItemPaths],
        },
      ];
      return opId;
    },
    applyProgress(ev: FileOpProgressEvent): void {
      updateTask(ev.opId, (prev) => {
        if (prev.phase === 'done' || prev.phase === 'cancelled') return prev;
        return {
          ...prev,
          kind: ev.kind,
          phase: ev.phase,
          totalItems: ev.totalItems > 0 ? ev.totalItems : prev.totalItems,
          processedItems: ev.processedItems,
          percent: ev.percent,
          currentItem: ev.currentItem ?? prev.currentItem,
        };
      });
      if (ev.phase === 'done') scheduleDismiss(ev.opId, DONE_DISMISS_MS);
      else if (ev.phase === 'cancelled') scheduleDismiss(ev.opId, CANCEL_DISMISS_MS);
    },
    complete(opId: number, finalCount?: number): void {
      updateTask(opId, (prev) => {
        const total = finalCount ?? (prev.totalItems > 0 ? prev.totalItems : prev.processedItems);
        return {
          ...prev,
          phase: 'done',
          totalItems: total,
          processedItems: total,
          percent: 100,
          cancelling: false,
          pendingPaths: [],
        };
      });
      if (tasks.some((t) => t.opId === opId)) scheduleDismiss(opId, DONE_DISMISS_MS);
    },
    requestCancel(opId: number): void {
      updateTask(opId, (prev) =>
        prev.phase === 'done' || prev.phase === 'cancelled' || prev.cancelling
          ? prev
          : { ...prev, cancelling: true },
      );
      void cancelFn(opId).catch(() => {});
    },
    markCancelled(opId: number): void {
      updateTask(opId, (prev) => ({
        ...prev,
        phase: 'cancelled',
        cancelling: false,
        pendingPaths: [],
      }));
      if (tasks.some((t) => t.opId === opId)) scheduleDismiss(opId, CANCEL_DISMISS_MS);
    },
    fail(opId: number): void {
      this.dismiss(opId);
    },
    dismiss(opId: number): void {
      clearTimer(opId);
      tasks = tasks.filter((t) => t.opId !== opId);
    },
    dispose(): void {
      for (const timer of timers.values()) clearTimeout(timer);
      timers.clear();
      tasks = [];
    },
  };
}

export type FileOpsStore = ReturnType<typeof createFileOpsStore>;
