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
