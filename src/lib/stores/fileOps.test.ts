import { afterEach, describe, expect, it, vi } from 'vitest';
import { createFileOpsStore } from './fileOps.svelte';

describe('createFileOpsStore', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('adds task immediately in preparing state with pendingPaths and clears on complete', () => {
    vi.useFakeTimers();
    const store = createFileOpsStore(vi.fn().mockResolvedValue(undefined));
    const opId = store.begin('recycle', 2, ['C:\\Temp\\A.txt', 'C:\\Temp\\B.txt']);

    expect(store.tasks).toHaveLength(1);
    expect(store.tasks[0].phase).toBe('preparing');
    expect(store.pendingPaths.has('c:\\temp\\a.txt')).toBe(true);
    expect(store.pendingPaths.has('c:\\temp\\b.txt')).toBe(true);

    store.applyProgress({
      opId,
      kind: 'recycle',
      phase: 'running',
      processedItems: 1,
      totalItems: 2,
      percent: 50,
      currentItem: 'A.txt',
    });
    expect(store.tasks[0].phase).toBe('running');
    expect(store.tasks[0].percent).toBe(50);
    expect(store.tasks[0].currentItem).toBe('A.txt');

    store.complete(opId, 2);
    expect(store.tasks[0].phase).toBe('done');
    expect(store.tasks[0].percent).toBe(100);
    expect(store.pendingPaths.size).toBe(0);

    vi.advanceTimersByTime(2600);
    expect(store.tasks).toHaveLength(0);
    store.dispose();
  });

  it('requests backend cancel, marks cancelled cleanly, and handles fail dismissal', () => {
    vi.useFakeTimers();
    const cancelSpy = vi.fn().mockResolvedValue(undefined);
    const store = createFileOpsStore(cancelSpy);
    const opId = store.begin('delete', 10, ['C:\\Temp\\Item.txt']);

    store.requestCancel(opId);
    expect(cancelSpy).toHaveBeenCalledWith(opId);
    expect(store.tasks[0].cancelling).toBe(true);

    store.markCancelled(opId);
    expect(store.tasks[0].phase).toBe('cancelled');
    expect(store.pendingPaths.size).toBe(0);

    vi.advanceTimersByTime(2200);
    expect(store.tasks).toHaveLength(0);

    const failId = store.begin('copy', 3, ['C:\\Temp\\C.txt']);
    expect(store.pendingPaths.size).toBe(1);
    store.fail(failId);
    expect(store.tasks).toHaveLength(0);
    expect(store.pendingPaths.size).toBe(0);
    store.dispose();
  });
});
