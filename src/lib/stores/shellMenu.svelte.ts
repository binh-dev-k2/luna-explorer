import {
  closeShellMenu,
  invokeShellMenuItem,
  queryShellMenu,
  type ShellMenuItem,
} from '../api';

export interface ShellMenuStoreDeps {
  runOp: (task: () => Promise<void>) => Promise<void>;
  refresh: () => Promise<void>;
}

function makeTargetKey(dir: string, names: readonly string[]): string {
  return `${dir}\0${names.join('\0')}`;
}

/** Manages on-demand async loading, deduplication, stale-session cancellation, and execution of Windows Shell addons. */
export function createShellMenuStore({ runOp, refresh }: ShellMenuStoreDeps) {
  let items = $state.raw<ShellMenuItem[]>([]);
  let loading = $state(false);
  let error = $state(false);
  let activeSessionId: number | null = null;
  let loadedKey: string | null = null;
  let requestSeq = 0;

  function releaseActive() {
    if (activeSessionId !== null) {
      const sid = activeSessionId;
      activeSessionId = null;
      void closeShellMenu(sid).catch(() => {});
    }
  }

  function load(dir: string, names: string[]) {
    releaseActive();
    const seq = ++requestSeq;
    const key = makeTargetKey(dir, names);
    loadedKey = key;
    items = [];
    loading = true;
    error = false;
    void queryShellMenu(dir, names)
      .then((res) => {
        if (seq !== requestSeq) {
          void closeShellMenu(res.sessionId).catch(() => {});
          return;
        }
        activeSessionId = res.sessionId;
        items = res.items;
        loading = false;
        error = false;
      })
      .catch(() => {
        if (seq === requestSeq) {
          loadedKey = null;
          loading = false;
          error = true;
        }
      });
  }

  return {
    get items() {
      return items;
    },
    get loading() {
      return loading;
    },
    get error() {
      return error;
    },
    load,
    /** Loads shell addons only once per open menu target; repeated hovers reuse the loaded session. */
    ensureLoaded(dir: string, names: string[]) {
      const key = makeTargetKey(dir, names);
      if (loadedKey === key && (loading || activeSessionId !== null)) {
        return;
      }
      load(dir, names);
    },
    invoke(cmdId: number) {
      const sid = activeSessionId;
      requestSeq += 1;
      activeSessionId = null;
      loadedKey = null;
      items = [];
      loading = false;
      error = false;
      if (sid === null) return;
      void runOp(async () => {
        await invokeShellMenuItem(sid, cmdId);
        await refresh();
      });
    },
    close() {
      requestSeq += 1;
      loadedKey = null;
      loading = false;
      error = false;
      items = [];
      releaseActive();
    },
  };
}
