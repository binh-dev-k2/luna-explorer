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

/** Manages async loading, stale-session cancellation, and execution of Windows Shell addons. */
export function createShellMenuStore({ runOp, refresh }: ShellMenuStoreDeps) {
  let items = $state.raw<ShellMenuItem[]>([]);
  let loading = $state(false);
  let activeSessionId: number | null = null;
  let requestSeq = 0;

  function releaseActive() {
    if (activeSessionId !== null) {
      const sid = activeSessionId;
      activeSessionId = null;
      void closeShellMenu(sid).catch(() => {});
    }
  }

  return {
    get items() {
      return items;
    },
    get loading() {
      return loading;
    },
    load(dir: string, names: string[]) {
      releaseActive();
      const seq = ++requestSeq;
      items = [];
      loading = true;
      void queryShellMenu(dir, names)
        .then((res) => {
          if (seq !== requestSeq) {
            void closeShellMenu(res.sessionId).catch(() => {});
            return;
          }
          activeSessionId = res.sessionId;
          items = res.items;
          loading = false;
        })
        .catch(() => {
          if (seq === requestSeq) {
            loading = false;
          }
        });
    },
    invoke(cmdId: number) {
      const sid = activeSessionId;
      requestSeq += 1;
      activeSessionId = null;
      items = [];
      loading = false;
      if (sid === null) return;
      void runOp(async () => {
        await invokeShellMenuItem(sid, cmdId);
        await refresh();
      });
    },
    close() {
      requestSeq += 1;
      loading = false;
      items = [];
      releaseActive();
    },
  };
}
