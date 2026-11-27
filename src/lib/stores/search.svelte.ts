import { searchFiles, type SearchHit, type SearchResponse } from '../api';

export type SearchScopeMode = 'folder' | 'drive' | 'all';

/** Resolves effective backend search scope from current path and selected scope mode. */
export function resolveSearchScope(currentPath: string, mode: SearchScopeMode): string | undefined {
  if (mode === 'all') {
    return undefined;
  }
  const trimmed = currentPath.trim();
  if (!trimmed) {
    return undefined;
  }
  if (mode === 'drive' && /^[a-zA-Z]:/.test(trimmed)) {
    return `${trimmed.slice(0, 2).toUpperCase()}\\`;
  }
  return trimmed;
}

/** Manages debounced Phase 6 search panel state with stale-result suppression and `$state.raw` hits. */
export function createSearchStore(
  runner: (query: string, scope?: string, fallbackDir?: string) => Promise<SearchResponse> = searchFiles,
  debounceMs = 50,
) {
  let open = $state(false);
  let query = $state('');
  let scopeMode = $state<SearchScopeMode>('folder');
  let hits = $state.raw<SearchHit[]>([]);
  let adminRequired = $state(false);
  let searchedScope = $state<string | null>(null);
  let loading = $state(false);
  let error = $state<unknown>(null);
  let elapsedMs = $state<number | null>(null);
  let activeIndex = $state(0);

  let timer: ReturnType<typeof setTimeout> | undefined;
  let activeSeq = 0;

  function clearTimer() {
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
  }

  function runSearch(rawQuery: string, currentPath: string, immediate = false) {
    clearTimer();
    const trimmed = rawQuery.trim();
    activeSeq += 1;
    const seq = activeSeq;
    error = null;

    if (!trimmed) {
      hits = [];
      adminRequired = false;
      searchedScope = null;
      loading = false;
      elapsedMs = null;
      activeIndex = 0;
      return;
    }

    loading = true;
    const exec = async () => {
      const started = performance.now();
      try {
        const scope = resolveSearchScope(currentPath, scopeMode);
        const fallbackDir = currentPath.trim() || undefined;
        const res = await runner(trimmed, scope, fallbackDir);
        if (seq !== activeSeq) return;
        hits = res.hits;
        adminRequired = res.adminRequired;
        searchedScope = res.searchedScope;
        activeIndex = 0;
        elapsedMs = Math.max(0, Math.round(performance.now() - started));
      } catch (err) {
        if (seq !== activeSeq) return;
        hits = [];
        adminRequired = false;
        searchedScope = null;
        error = err;
        elapsedMs = null;
      } finally {
        if (seq === activeSeq) {
          loading = false;
        }
      }
    };

    if (immediate || debounceMs <= 0) {
      void exec();
    } else {
      timer = setTimeout(() => {
        timer = undefined;
        void exec();
      }, debounceMs);
    }
  }

  return {
    get open() { return open; },
    get query() { return query; },
    get scopeMode() { return scopeMode; },
    get hits() { return hits; },
    get adminRequired() { return adminRequired; },
    get searchedScope() { return searchedScope; },
    get loading() { return loading; },
    get error() { return error; },
    get elapsedMs() { return elapsedMs; },
    get activeIndex() { return activeIndex; },
    openPanel(currentPath: string) {
      open = true;
      if (query.trim()) {
        runSearch(query, currentPath, true);
      }
    },
    closePanel() {
      clearTimer();
      activeSeq += 1;
      open = false;
      loading = false;
    },
    togglePanel(currentPath: string) {
      if (open) this.closePanel();
      else this.openPanel(currentPath);
    },
    setQuery(next: string, currentPath: string) {
      query = next;
      runSearch(next, currentPath, false);
    },
    setScopeMode(next: SearchScopeMode, currentPath: string) {
      if (scopeMode === next) return;
      scopeMode = next;
      if (query.trim()) {
        runSearch(query, currentPath, true);
      }
    },
    setActiveIndex(idx: number) {
      if (hits.length === 0) activeIndex = 0;
      else activeIndex = Math.max(0, Math.min(idx, hits.length - 1));
    },
    moveActive(delta: number) {
      if (hits.length === 0) return;
      activeIndex = (activeIndex + delta + hits.length) % hits.length;
    },
    dispose() {
      clearTimer();
      activeSeq += 1;
    },
  };
}

export type SearchStore = ReturnType<typeof createSearchStore>;
