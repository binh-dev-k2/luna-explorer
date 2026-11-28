import {
  getSettings,
  setSettings,
  type AppSettings,
  type DefaultExplorerPrompt,
  type ViewMode,
} from '../api';

export const DEFAULT_EXPLORER_SNOOZE_MS = 7 * 24 * 60 * 60 * 1000;
const VIEW_MODES: readonly ViewMode[] = ['details', 'grid96', 'grid192'];

export interface SettingsTransport {
  load(): Promise<AppSettings>;
  save(settings: AppSettings): Promise<void>;
}

const defaultTransport: SettingsTransport = {
  load: getSettings,
  save: setSettings,
};

function parsePrompt(raw: unknown): DefaultExplorerPrompt {
  return raw === 'snoozed' || raw === 'dismissed' ? raw : 'unasked';
}

/** Reactive store managing persisted visibility, view mode, preview pane, and default-explorer prompt settings. */
export function createSettingsStore(transport: SettingsTransport = defaultTransport) {
  let showHidden = $state(true);
  let showExtensions = $state(true);
  let viewMode = $state<ViewMode>('details');
  let previewOpen = $state(false);
  let defaultExplorerPrompt = $state<DefaultExplorerPrompt>('unasked');
  let defaultExplorerSnoozeUntil = $state(0);
  let loaded = $state(false);
  let saveTimer: ReturnType<typeof setTimeout> | undefined;

  function snapshot(): AppSettings {
    return {
      showHidden,
      showExtensions,
      viewMode,
      previewOpen,
      defaultExplorerPrompt,
      defaultExplorerSnoozeUntil,
    };
  }

  function scheduleSave() {
    if (saveTimer !== undefined) clearTimeout(saveTimer);
    const payload = snapshot();
    saveTimer = setTimeout(() => {
      saveTimer = undefined;
      void transport.save(payload).catch(() => {});
    }, 200);
  }

  return {
    get showHidden() { return showHidden; },
    get showExtensions() { return showExtensions; },
    get viewMode() { return viewMode; },
    get previewOpen() { return previewOpen; },
    get defaultExplorerPrompt() { return defaultExplorerPrompt; },
    get defaultExplorerSnoozeUntil() { return defaultExplorerSnoozeUntil; },
    get loaded() { return loaded; },
    async load() {
      try {
        const s = await transport.load();
        showHidden = s.showHidden;
        showExtensions = s.showExtensions;
        viewMode = s.viewMode;
        previewOpen = s.previewOpen;
        defaultExplorerPrompt = parsePrompt(s.defaultExplorerPrompt);
        defaultExplorerSnoozeUntil =
          typeof s.defaultExplorerSnoozeUntil === 'number' && Number.isFinite(s.defaultExplorerSnoozeUntil)
            ? s.defaultExplorerSnoozeUntil
            : 0;
      } catch {
        // Keep defaults if settings read fails.
      } finally {
        loaded = true;
      }
    },
    toggleHidden() {
      showHidden = !showHidden;
      scheduleSave();
    },
    toggleExtensions() {
      showExtensions = !showExtensions;
      scheduleSave();
    },
    setViewMode(mode: ViewMode) {
      viewMode = mode;
      scheduleSave();
    },
    cycleViewMode() {
      const idx = VIEW_MODES.indexOf(viewMode);
      viewMode = VIEW_MODES[(idx + 1) % VIEW_MODES.length];
      scheduleSave();
    },
    togglePreview() {
      previewOpen = !previewOpen;
      scheduleSave();
    },
    snoozeDefaultExplorerPrompt(nowMs = Date.now()) {
      defaultExplorerPrompt = 'snoozed';
      defaultExplorerSnoozeUntil = nowMs + DEFAULT_EXPLORER_SNOOZE_MS;
      scheduleSave();
    },
    dismissDefaultExplorerPrompt() {
      defaultExplorerPrompt = 'dismissed';
      defaultExplorerSnoozeUntil = 0;
      scheduleSave();
    },
    dispose() {
      if (saveTimer !== undefined) {
        clearTimeout(saveTimer);
        saveTimer = undefined;
      }
    },
  };
}

export type SettingsStore = ReturnType<typeof createSettingsStore>;
