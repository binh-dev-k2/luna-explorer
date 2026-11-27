use crate::model::ShellMenuItem;
use crate::shell::icon::hbitmap_to_png_data_url;
use std::mem::size_of;
use windows::core::{PSTR, PWSTR};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{IContextMenu, IContextMenu2, IContextMenu3, GCS_VERBW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMenuItemCount, GetMenuItemInfoW, HMENU, MENUITEMINFOW, MFS_DISABLED, MFT_SEPARATOR,
    MIIM_BITMAP, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, WM_INITMENUPOPUP,
};

pub(crate) const SHELL_CMD_FIRST: u32 = 100;
pub(crate) const SHELL_CMD_LAST: u32 = 0x7FFF;
const MAX_SUBMENU_DEPTH: u8 = 2;

fn init_submenu(cm2: Option<&IContextMenu2>, cm3: Option<&IContextMenu3>, sub: HMENU, pos: u32) {
    let wp = WPARAM(sub.0 as usize);
    let lp = LPARAM(pos as isize);
    if let Some(c3) = cm3 {
        let mut res = LRESULT(0);
        // SAFETY: Prompts `IContextMenu3` handlers to lazily populate submenu children.
        if unsafe { c3.HandleMenuMsg2(WM_INITMENUPOPUP, wp, lp, Some(&raw mut res)) }.is_ok() {
            return;
        }
    }
    if let Some(c2) = cm2 {
        // SAFETY: Fallback notification for `IContextMenu2` submenu handlers.
        let _ = unsafe { c2.HandleMenuMsg(WM_INITMENUPOPUP, wp, lp) };
    }
}

fn read_menu_string(hmenu: HMENU, pos: u32, cch: u32) -> String {
    if cch == 0 {
        return String::new();
    }
    let mut buf = vec![0u16; cch as usize + 1];
    let mut mii = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_STRING,
        dwTypeData: PWSTR(buf.as_mut_ptr()),
        cch: buf.len() as u32,
        ..Default::default()
    };
    // SAFETY: Reads UTF-16 label into `buf` for valid item `pos` in `hmenu`.
    if unsafe { GetMenuItemInfoW(hmenu, pos, true, &raw mut mii) }.is_err() {
        return String::new();
    }
    let end = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn get_command_verb(cm: &IContextMenu, cmd_id: u32) -> Option<String> {
    if cmd_id < SHELL_CMD_FIRST {
        return None;
    }
    let mut buf = [0u16; 128];
    // SAFETY: `buf` is valid UTF-16 output buffer passed to `IContextMenu::GetCommandString`.
    let hr = unsafe {
        cm.GetCommandString(
            (cmd_id - SHELL_CMD_FIRST) as usize,
            GCS_VERBW,
            None,
            PSTR(buf.as_mut_ptr().cast::<u8>()),
            buf.len() as u32,
        )
    };
    if hr.is_err() {
        return None;
    }
    let end = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

pub(crate) fn read_menu_items(
    hmenu: HMENU,
    cm: &IContextMenu,
    cm2: Option<&IContextMenu2>,
    cm3: Option<&IContextMenu3>,
    depth: u8,
) -> Vec<ShellMenuItem> {
    // SAFETY: `hmenu` belongs to this worker thread for the duration of the session.
    let count = unsafe { GetMenuItemCount(Some(hmenu)) };
    if count <= 0 {
        return Vec::new();
    }
    let mut items = Vec::with_capacity(count as usize);
    for pos in 0..(count as u32) {
        let mut mii = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_STRING | MIIM_FTYPE | MIIM_ID | MIIM_SUBMENU | MIIM_STATE | MIIM_BITMAP,
            ..Default::default()
        };
        // SAFETY: Queries metadata and string length (`cch`) at position `pos`.
        if unsafe { GetMenuItemInfoW(hmenu, pos, true, &raw mut mii) }.is_err() {
            continue;
        }
        if (mii.fType.0 & MFT_SEPARATOR.0) != 0 {
            items.push(ShellMenuItem {
                id: 0,
                label: String::new(),
                icon: None,
                disabled: false,
                separator: true,
                children: Vec::new(),
            });
            continue;
        }
        let label = clean_menu_label(&read_menu_string(hmenu, pos, mii.cch));
        if label.is_empty() {
            continue;
        }
        if depth == 0 && mii.hSubMenu.is_invalid() {
            if let Some(verb) = get_command_verb(cm, mii.wID) {
                if is_duplicate_builtin_verb(&verb) {
                    continue;
                }
            }
        }
        let children = if !mii.hSubMenu.is_invalid() {
            if depth >= MAX_SUBMENU_DEPTH {
                continue;
            }
            init_submenu(cm2, cm3, mii.hSubMenu, pos);
            let sub = read_menu_items(mii.hSubMenu, cm, cm2, cm3, depth + 1);
            if sub.is_empty() {
                continue;
            }
            sub
        } else {
            Vec::new()
        };
        items.push(ShellMenuItem {
            id: mii.wID,
            label,
            icon: hbitmap_to_png_data_url(mii.hbmpItem),
            disabled: (mii.fState.0 & MFS_DISABLED.0) != 0,
            separator: false,
            children,
        });
    }
    normalize_separators(items)
}

pub(crate) fn clean_menu_label(raw: &str) -> String {
    let base = raw.split('\t').next().unwrap_or(raw);
    let mut out = String::with_capacity(base.len());
    let mut chars = base.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            if chars.peek() == Some(&'&') {
                let _ = chars.next();
                out.push('&');
            }
        } else {
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

pub(crate) fn is_duplicate_builtin_verb(verb: &str) -> bool {
    matches!(
        verb.trim().to_ascii_lowercase().as_str(),
        "open"
            | "cut"
            | "copy"
            | "paste"
            | "delete"
            | "rename"
            | "properties"
            | "pintohome"
            | "copyaspath"
            | "explore"
    )
}

pub(crate) fn normalize_separators(items: Vec<ShellMenuItem>) -> Vec<ShellMenuItem> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if item.separator {
            if out.is_empty()
                || out
                    .last()
                    .is_some_and(|prev: &ShellMenuItem| prev.separator)
            {
                continue;
            }
            out.push(item);
        } else {
            out.push(item);
        }
    }
    while out.last().is_some_and(|item| item.separator) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{clean_menu_label, is_duplicate_builtin_verb, normalize_separators};
    use crate::model::ShellMenuItem;

    fn dummy_item(id: u32, separator: bool) -> ShellMenuItem {
        ShellMenuItem {
            id,
            label: if separator {
                String::new()
            } else {
                format!("Item {id}")
            },
            icon: None,
            disabled: false,
            separator,
            children: Vec::new(),
        }
    }

    #[test]
    fn clean_menu_label_handles_mnemonics_escaped_ampersands_and_tabs() {
        assert_eq!(clean_menu_label("&Extract Here"), "Extract Here");
        assert_eq!(clean_menu_label("Cut && Paste\tCtrl+X"), "Cut & Paste");
        assert_eq!(clean_menu_label("  &Open\tEnter "), "Open");
    }

    #[test]
    fn duplicate_builtin_verbs_filtered_case_insensitively() {
        for v in [
            "open",
            "Cut",
            "COPY",
            "paste",
            "Delete",
            "rename",
            "Properties",
            "PinToHome",
            "copyaspath",
            "explore",
        ] {
            assert!(is_duplicate_builtin_verb(v), "expected duplicate: {v}");
        }
        for v in ["winrar", "pintostartscreen", "link", ""] {
            assert!(!is_duplicate_builtin_verb(v), "unexpected duplicate: {v}");
        }
    }

    #[test]
    fn normalize_separators_strips_leading_trailing_and_consecutive() {
        let raw = vec![
            dummy_item(0, true),
            dummy_item(100, false),
            dummy_item(0, true),
            dummy_item(0, true),
            dummy_item(101, false),
            dummy_item(0, true),
        ];
        let cleaned = normalize_separators(raw);
        assert_eq!(cleaned.len(), 3);
        assert!(!cleaned[0].separator && cleaned[1].separator && !cleaned[2].separator);
    }
}
