export type ThemeMode = 'dark' | 'light';

const THEME_STORAGE_KEY = 'luna.theme';

function readThemePref(): ThemeMode {
  if (typeof window === 'undefined' || typeof localStorage === 'undefined') {
    return 'dark';
  }
  try {
    return localStorage.getItem(THEME_STORAGE_KEY) === 'light' ? 'light' : 'dark';
  } catch {
    return 'dark';
  }
}

function persistThemePref(mode: ThemeMode): void {
  if (typeof window === 'undefined' || typeof localStorage === 'undefined') {
    return;
  }
  try {
    localStorage.setItem(THEME_STORAGE_KEY, mode);
  } catch {
    // Ignore storage failures in restricted environments.
  }
}

function applyThemeToDocument(mode: ThemeMode): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  if (root) {
    root.dataset.theme = mode;
    if (root.style) {
      root.style.backgroundColor = mode === 'light' ? '#ffffff' : '#0a0a0a';
    }
  }
  if (typeof document.querySelector === 'function') {
    const meta = document.querySelector('meta[name="color-scheme"]');
    if (meta) meta.setAttribute('content', mode);
  }
}

export function createThemeStore() {
  const initialMode = readThemePref();
  applyThemeToDocument(initialMode);
  let mode = $state<ThemeMode>(initialMode);

  function setMode(next: ThemeMode): void {
    mode = next;
    persistThemePref(next);
    applyThemeToDocument(next);
  }

  return {
    get mode(): ThemeMode {
      return mode;
    },
    setMode,
    toggle(): void {
      setMode(mode === 'dark' ? 'light' : 'dark');
    },
  };
}

export type ThemeStore = ReturnType<typeof createThemeStore>;
