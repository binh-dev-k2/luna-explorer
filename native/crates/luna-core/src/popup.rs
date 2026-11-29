//! Plain popup menus for Luna's own commands (column chooser, sidebar pins).

use crate::path::to_wide_z;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, TrackPopupMenuEx, MENU_ITEM_FLAGS, MF_CHECKED,
    MF_GRAYED, MF_SEPARATOR, MF_STRING, TPM_RETURNCMD, TPM_RIGHTBUTTON,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item<'a> {
    Action {
        id: u32,
        label: &'a str,
        checked: bool,
        enabled: bool,
    },
    Separator,
}

impl<'a> Item<'a> {
    pub fn action(id: u32, label: &'a str) -> Self {
        Self::Action {
            id,
            label,
            checked: false,
            enabled: true,
        }
    }

    pub fn check(id: u32, label: &'a str, checked: bool) -> Self {
        Self::Action {
            id,
            label,
            checked,
            enabled: true,
        }
    }
}

/// Shows the menu at screen point `at`; returns the chosen id (`None` when dismissed).
pub fn popup(owner: HWND, at: POINT, items: &[Item]) -> Option<u32> {
    // SAFETY: A popup menu we own and destroy below.
    let menu = unsafe { CreatePopupMenu() }.ok()?;
    for item in items {
        match *item {
            Item::Separator => {
                // SAFETY: Appending to our own menu.
                let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) };
            }
            Item::Action {
                id,
                label,
                checked,
                enabled,
            } => {
                let mut flags: MENU_ITEM_FLAGS = MF_STRING;
                if checked {
                    flags |= MF_CHECKED;
                }
                if !enabled {
                    flags |= MF_GRAYED;
                }
                let wide = to_wide_z(label);
                // SAFETY: Appending to our own menu; `wide` outlives the call.
                let _ = unsafe { AppendMenuW(menu, flags, id as usize, PCWSTR(wide.as_ptr())) };
            }
        }
    }
    // SAFETY: Modal menu loop on the owner thread; returns the chosen id (0 = dismissed).
    let cmd = unsafe {
        TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            at.x,
            at.y,
            owner,
            None,
        )
    }
    .0 as u32;
    // SAFETY: Destroying the menu we created, once.
    let _ = unsafe { DestroyMenu(menu) };
    (cmd != 0).then_some(cmd)
}
