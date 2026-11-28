import {
  getDefaultExplorerStatus,
  setDefaultExplorer,
  type DefaultExplorerStatus,
} from '../apiOps';

function createDefaultExplorerStore() {
  let status = $state<DefaultExplorerStatus | null>(null);
  let loading = $state(true);
  let busy = $state(false);
  let rawError = $state<unknown>(null);
  let inflightRefresh: Promise<void> | null = null;

  async function refresh(): Promise<void> {
    if (inflightRefresh) return inflightRefresh;
    if (status === null) loading = true;
    rawError = null;
    inflightRefresh = (async () => {
      try {
        status = await getDefaultExplorerStatus();
      } catch (err) {
        rawError = err;
      } finally {
        loading = false;
        inflightRefresh = null;
      }
    })();
    return inflightRefresh;
  }

  async function apply(enabled: boolean): Promise<boolean> {
    if (busy) return false;
    busy = true;
    rawError = null;
    try {
      status = await setDefaultExplorer(enabled);
      return true;
    } catch (err) {
      rawError = err;
      return false;
    } finally {
      busy = false;
    }
  }

  return {
    get status() { return status; },
    get loading() { return loading; },
    get busy() { return busy; },
    get rawError() { return rawError; },
    refresh,
    apply,
  };
}

export const defaultExplorerStore = createDefaultExplorerStore();
