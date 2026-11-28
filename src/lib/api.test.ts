import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({
  Channel: vi.fn(),
  invoke: vi.fn(),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(),
}));

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  extractErrorMessage,
  getDefaultExplorerStatus,
  onOpenFolderTab,
  parseAppError,
  setDefaultExplorer,
  takeInitialOpenPath,
} from './api';

describe('parseAppError and extractErrorMessage', () => {
  afterEach(() => {
    vi.clearAllMocks();
  });

  it('parses string errors with UNKNOWN code', () => {
    expect(parseAppError('Permission denied')).toEqual({
      code: 'UNKNOWN',
      message: 'Permission denied',
    });
    expect(extractErrorMessage('Permission denied')).toBe('Permission denied');
  });

  it('parses structured Rust AppError payloads and Error instances', () => {
    expect(
      parseAppError({ code: 'ACCESS_DENIED', message: 'Không có quyền truy cập: C:\\Secret' }),
    ).toEqual({
      code: 'ACCESS_DENIED',
      message: 'Không có quyền truy cập: C:\\Secret',
    });
    expect(parseAppError(new Error('Disk disconnected'))).toEqual({
      code: 'UNKNOWN',
      message: 'Disk disconnected',
    });
  });

  it('falls back cleanly for missing message or non-object errors', () => {
    const parsedNull = parseAppError(null);
    expect(parsedNull.code).toBe('UNKNOWN');
    expect(parsedNull.message.length).toBeGreaterThan(0);

    const parsedEmptyMsg = parseAppError({ code: 'TIMEOUT', message: '' });
    expect(parsedEmptyMsg.code).toBe('TIMEOUT');
    expect(parsedEmptyMsg.message).toBe(extractErrorMessage({}));
  });

  it('invokes Phase 7 default-explorer status, toggle, launch-path, and single-instance APIs', async () => {
    const statusOff = {
      enabled: false,
      debugBlocked: false,
      stalePathDetected: false,
      registeredCommand: null,
      currentExe: 'C:\\Apps\\luna-explorer.exe',
      state: 'disabled' as const,
      policy: 'userChoice' as const,
    };
    const statusOn = {
      ...statusOff,
      enabled: true,
      state: 'enabled' as const,
      registeredCommand: '"C:\\Apps\\luna-explorer.exe" "%1"',
    };
    vi.mocked(invoke)
      .mockResolvedValueOnce(statusOff)
      .mockResolvedValueOnce(statusOn)
      .mockResolvedValueOnce('D:\\Work');
    vi.mocked(listen).mockResolvedValueOnce(() => {});

    expect(await getDefaultExplorerStatus()).toEqual(statusOff);
    expect(await setDefaultExplorer(true)).toEqual(statusOn);
    expect(await takeInitialOpenPath()).toBe('D:\\Work');

    expect(invoke).toHaveBeenNthCalledWith(1, 'get_default_explorer_status');
    expect(invoke).toHaveBeenNthCalledWith(2, 'set_default_explorer', { enabled: true });
    expect(invoke).toHaveBeenNthCalledWith(3, 'take_initial_open_path');

    const cb = vi.fn();
    await onOpenFolderTab(cb);
    expect(listen).toHaveBeenCalledTimes(1);
    const [eventName, handler] = vi.mocked(listen).mock.calls[0];
    expect(eventName).toBe('open-folder-tab');
    (handler as (ev: { payload: string }) => void)({ payload: 'C:\\Users' });
    expect(cb).toHaveBeenCalledWith('C:\\Users');
  });
});
