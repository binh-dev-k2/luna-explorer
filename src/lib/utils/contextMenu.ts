import type { ShellMenuItem } from '../api';
import type { TranslationKey } from '../i18n/vi';
import type { ContextMenuActionId, ContextMenuState } from '../stores/fileActions.svelte';

export interface ContextMenuItem {
  id: ContextMenuActionId;
  label: string;
  shortcut?: string;
  bold?: boolean;
  danger?: boolean;
}

type Translator = (key: TranslationKey) => string;

/** Builds the ordered, grouped context-menu items for the given right-click target state. */
export function buildContextMenuGroups(menu: ContextMenuState, t: Translator): ContextMenuItem[][] {
  const navGroup: ContextMenuItem[] = [];
  if (menu.canOpen) navGroup.push({ id: 'open', label: t('ctxOpen'), shortcut: 'Enter', bold: true });
  if (menu.canOpenInNewTab) navGroup.push({ id: 'openInNewTab', label: t('ctxOpenInNewTab') });
  if (menu.terminalDir) navGroup.push({ id: 'openTerminal', label: t('ctxOpenTerminal') });
  navGroup.push({ id: 'copyPath', label: t('ctxCopyPath') });
  if (menu.showPin) {
    navGroup.push({
      id: 'togglePin',
      label: t(menu.isPinned ? 'ctxUnpinFolder' : 'ctxPinFolder'),
    });
  }

  const clipGroup: ContextMenuItem[] = [];
  if (menu.hasSelection) {
    clipGroup.push({ id: 'cut', label: t('ctxCut'), shortcut: 'Ctrl+X' });
    clipGroup.push({ id: 'copy', label: t('ctxCopy'), shortcut: 'Ctrl+C' });
  }
  clipGroup.push({ id: 'paste', label: t('ctxPaste'), shortcut: 'Ctrl+V' });

  const editGroup: ContextMenuItem[] = [];
  if (menu.canRename) editGroup.push({ id: 'rename', label: t('ctxRename'), shortcut: 'F2' });
  if (!menu.hasSelection) {
    editGroup.push({ id: 'newFile', label: t('newFile'), shortcut: 'Ctrl+Alt+N' });
    editGroup.push({ id: 'newFolder', label: t('newFolder'), shortcut: 'Ctrl+Shift+N' });
    editGroup.push({ id: 'refresh', label: t('refresh'), shortcut: 'F5' });
  }

  const deleteGroup: ContextMenuItem[] = menu.hasSelection
    ? [
        { id: 'recycle', label: t('ctxRecycle'), shortcut: 'Del' },
        { id: 'deleteForever', label: t('deleteForever'), shortcut: 'Shift+Del', danger: true },
      ]
    : [];

  const metaGroup: ContextMenuItem[] = [];
  if (menu.propertiesTarget) metaGroup.push({ id: 'properties', label: t('ctxProperties') });
  metaGroup.push({ id: 'moreOptions', label: t('ctxMoreOptions'), shortcut: 'Shift+Right-Click' });

  return [navGroup, clipGroup, editGroup, deleteGroup, metaGroup].filter((g) => g.length > 0);
}

export interface FlyoutPos {
  x: number;
  y: number;
  anchorTop: number;
  anchorLeft: number;
  anchorRight: number;
}

/** Places a flyout submenu beside `rect` without overflowing the viewport. */
export function placeFlyoutBeside(rect: DOMRect, width: number, height: number): FlyoutPos {
  const x =
    rect.right + 4 + width <= window.innerWidth - 8
      ? rect.right + 4
      : Math.max(8, rect.left - width - 4);
  const y = Math.max(8, Math.min(rect.top - 4, window.innerHeight - height - 8));
  return { x, y, anchorTop: rect.top, anchorLeft: rect.left, anchorRight: rect.right };
}

/** Re-clamps an open flyout position after its async content changes size. */
export function clampFlyoutToRect(pos: FlyoutPos, panelRect: DOMRect): FlyoutPos | null {
  const x =
    pos.anchorRight + 4 + panelRect.width <= window.innerWidth - 8
      ? pos.anchorRight + 4
      : Math.max(8, pos.anchorLeft - panelRect.width - 4);
  const y = Math.max(8, Math.min(pos.anchorTop - 4, window.innerHeight - panelRect.height - 8));
  return Math.abs(x - pos.x) > 1 || Math.abs(y - pos.y) > 1 ? { ...pos, x, y } : null;
}

/** Moves focus cyclically across enabled menu items for ArrowUp/ArrowDown/Home/End. */
export function handleMenuArrowNav(
  ev: KeyboardEvent,
  items: HTMLButtonElement[],
  current: HTMLButtonElement | null,
): boolean {
  if (items.length === 0) return false;
  const idx = current ? items.indexOf(current) : -1;
  if (idx < 0) return false;
  if (ev.key === 'ArrowDown') items[(idx + 1) % items.length].focus();
  else if (ev.key === 'ArrowUp') items[(idx - 1 + items.length) % items.length].focus();
  else if (ev.key === 'Home') items[0].focus();
  else if (ev.key === 'End') items[items.length - 1].focus();
  else return false;
  ev.preventDefault();
  return true;
}

export interface PartitionedShellMenu {
  promoted: ShellMenuItem[];
  remaining: ShellMenuItem[];
}

const PROMOTED_RULES: readonly { priority: number; pattern: RegExp }[] = [
  { priority: 1, pattern: /^(open with|mở bằng)(\.{3}|…)?$/i },
  { priority: 2, pattern: /\b(winrar|7-zip|nanazip|bandizip|peazip)\b|^(extract\b|compress to|giải nén|nén thành)/i },
  {
    priority: 3,
    pattern:
      /\bnotepad\+\+(?!\w)|\b(intellij|webstorm|pycharm|rider|goland|clion|phpstorm|android studio|visual studio|vs\s?code|open with code|cursor|antigravity|sublime|git bash|git gui|tortoisegit|tortoisesvn)\b/i,
  },
  { priority: 4, pattern: /^(send to|gửi tới|gửi đến)\b/i },
  { priority: 5, pattern: /\bnotepad\b/i },
];

function promotedShellPriority(label: string): number | null {
  for (const rule of PROMOTED_RULES) {
    if (rule.pattern.test(label)) return rule.priority;
  }
  return null;
}

function stripSeparators(items: ShellMenuItem[]): ShellMenuItem[] {
  const out: ShellMenuItem[] = [];
  for (const item of items) {
    if (item.separator && (out.length === 0 || out[out.length - 1].separator)) continue;
    out.push(item);
  }
  while (out.length > 0 && out[out.length - 1].separator) out.pop();
  return out;
}

/** Splits top-level shell extensions into high-value main-menu actions and overflow items without duplicates. */
export function partitionShellItems(items: readonly ShellMenuItem[], maxPromoted = 5): PartitionedShellMenu {
  if (maxPromoted <= 0 || items.length === 0) {
    return { promoted: [], remaining: stripSeparators([...items]) };
  }
  const candidates: { item: ShellMenuItem; index: number; priority: number }[] = [];
  for (let i = 0; i < items.length; i += 1) {
    const item = items[i];
    if (item.separator || item.disabled) continue;
    const priority = promotedShellPriority(item.label);
    if (priority !== null) candidates.push({ item, index: i, priority });
  }
  candidates.sort((a, b) => a.priority - b.priority || a.index - b.index);
  const chosen = candidates.slice(0, maxPromoted);
  const chosenIndices = new Set(chosen.map((c) => c.index));
  const remainingRaw: ShellMenuItem[] = [];
  for (let i = 0; i < items.length; i += 1) {
    if (!chosenIndices.has(i)) remainingRaw.push(items[i]);
  }
  return {
    promoted: chosen.map((c) => c.item),
    remaining: stripSeparators(remainingRaw),
  };
}
