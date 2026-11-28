import type { DefaultExplorerPrompt, DefaultExplorerStatus } from '../api';

export interface BannerPromptState {
  loaded: boolean;
  defaultExplorerPrompt: DefaultExplorerPrompt;
  defaultExplorerSnoozeUntil: number;
}

/** Returns true when first-run or 7-day-snoozed default-explorer prompt banner should appear. */
export function shouldShowDefaultExplorerBanner(
  status: DefaultExplorerStatus | null,
  prompt: BannerPromptState,
  nowMs = Date.now(),
): boolean {
  if (!prompt.loaded || !status || status.enabled || status.debugBlocked) {
    return false;
  }
  if (
    status.policy === 'forceDisabled' ||
    status.policy === 'forceEnabled' ||
    status.state === 'policyDisabled' ||
    status.state === 'policyEnabled'
  ) {
    return false;
  }
  if (prompt.defaultExplorerPrompt === 'unasked') {
    return true;
  }
  if (prompt.defaultExplorerPrompt === 'dismissed') {
    return false;
  }
  return nowMs >= prompt.defaultExplorerSnoozeUntil;
}
