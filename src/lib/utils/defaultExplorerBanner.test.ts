import { describe, expect, it } from 'vitest';
import type { DefaultExplorerStatus } from '../api';
import { shouldShowDefaultExplorerBanner } from './defaultExplorerBanner';

function makeStatus(overrides: Partial<DefaultExplorerStatus> = {}): DefaultExplorerStatus {
  return {
    enabled: false,
    debugBlocked: false,
    stalePathDetected: false,
    registeredCommand: null,
    currentExe: 'C:\\Apps\\luna-explorer.exe',
    state: 'disabled',
    policy: 'userChoice',
    ...overrides,
  };
}

describe('shouldShowDefaultExplorerBanner', () => {
  it('hides banner until settings and status are loaded, or when already default or debug blocked', () => {
    const unasked = { loaded: true, defaultExplorerPrompt: 'unasked' as const, defaultExplorerSnoozeUntil: 0 };
    expect(shouldShowDefaultExplorerBanner(makeStatus(), { ...unasked, loaded: false })).toBe(false);
    expect(shouldShowDefaultExplorerBanner(null, unasked)).toBe(false);
    expect(shouldShowDefaultExplorerBanner(makeStatus({ enabled: true, state: 'enabled' }), unasked)).toBe(false);
    expect(shouldShowDefaultExplorerBanner(makeStatus({ debugBlocked: true }), unasked)).toBe(false);
  });

  it('hides banner whenever administrator policy forbids or forces default explorer', () => {
    const unasked = { loaded: true, defaultExplorerPrompt: 'unasked' as const, defaultExplorerSnoozeUntil: 0 };
    expect(
      shouldShowDefaultExplorerBanner(
        makeStatus({ policy: 'forceDisabled', state: 'policyDisabled' }),
        unasked,
      ),
    ).toBe(false);
    expect(
      shouldShowDefaultExplorerBanner(
        makeStatus({ policy: 'forceEnabled', state: 'policyEnabled' }),
        unasked,
      ),
    ).toBe(false);
  });

  it('respects unasked, dismissed, and 7-day snooze expiration window', () => {
    const sevenDaysMs = 7 * 24 * 60 * 60 * 1000;
    const base = 1_700_000_000_000;
    const status = makeStatus();

    expect(
      shouldShowDefaultExplorerBanner(status, {
        loaded: true,
        defaultExplorerPrompt: 'unasked',
        defaultExplorerSnoozeUntil: 0,
      }),
    ).toBe(true);

    expect(
      shouldShowDefaultExplorerBanner(status, {
        loaded: true,
        defaultExplorerPrompt: 'dismissed',
        defaultExplorerSnoozeUntil: 0,
      }),
    ).toBe(false);

    const snoozed = {
      loaded: true,
      defaultExplorerPrompt: 'snoozed' as const,
      defaultExplorerSnoozeUntil: base + sevenDaysMs,
    };
    expect(shouldShowDefaultExplorerBanner(status, snoozed, base + sevenDaysMs - 1)).toBe(false);
    expect(shouldShowDefaultExplorerBanner(status, snoozed, base + sevenDaysMs)).toBe(true);
  });
});
