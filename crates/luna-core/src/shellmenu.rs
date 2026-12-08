//! Native shell context menus (`IContextMenu`): every verb and shell extension Explorer shows
//! (Open with, Send to, 7-Zip, Git, …). Must run on the UI thread with COM (STA) initialized.
//!
//! Owner-drawn submenus need `WM_INITMENUPOPUP`/`WM_DRAWITEM`/`WM_MEASUREITEM`/`WM_MENUCHAR`
//! forwarded to [`handle_menu_msg`] while the menu is tracking; [`show`] reports the active menu
//! through a callback so the window can install that forwarding.

use crate::path::to_wide_z;
use crate::CoreError;
use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IContextMenu, IContextMenu3, ILFindLastID, ILFree, IShellFolder, SHBindToParent,
    SHGetDesktopFolder, SHParseDisplayName, CMF_EXPLORE, CMF_EXTENDEDVERBS, CMF_NORMAL,
    CMIC_MASK_PTINVOKE, CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, GetMenuItemCount, InsertMenuW, TrackPopupMenuEx, HMENU,
    MF_BYPOSITION, MF_SEPARATOR, MF_STRING, SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON,
};

/// `CMIC_MASK_UNICODE` (shobjidl.h): `lpVerbW` and friends are valid.
const CMIC_MASK_UNICODE: u32 = 0x0000_4000;
/// Shell command ids start here; ids below are free for the caller's own items.
const FIRST_CMD: u32 = 0x100;
const LAST_CMD: u32 = 0x7FFF;

/// Owned absolute PIDL, freed on drop.
struct Pidl(*mut ITEMIDLIST);

impl Drop for Pidl {
    fn drop(&mut self) {
        // SAFETY: Allocated by SHParseDisplayName and freed exactly once.
        unsafe { ILFree(Some(self.0)) };
    }
}

fn win(e: &windows::core::Error, what: &str) -> CoreError {
    CoreError::Win32 {
        code: e.code().0 as u32,
        path: what.to_owned(),
    }
}

fn parse(path: &str) -> Result<Pidl, CoreError> {
    let wide = to_wide_z(path);
    let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `wide` is NUL-terminated; `pidl` receives a shell allocation we own.
    unsafe { SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &raw mut pidl, 0, None) }
        .map_err(|e| win(&e, path))?;
    Ok(Pidl(pidl))
}

/// Context menu for `names` inside folder `dir` (all items share that parent).
pub fn for_items(owner: HWND, dir: &str, names: &[String]) -> Result<IContextMenu, CoreError> {
    let paths: Vec<String> = names.iter().map(|n| crate::path::join(dir, n)).collect();
    ui_object(owner, &paths)
}

/// A shell UI object (`IContextMenu`, `IDataObject`, `IDropTarget`, …) for absolute `paths`
/// that share one parent folder.
pub(crate) fn ui_object<T: Interface>(owner: HWND, paths: &[String]) -> Result<T, CoreError> {
    let pidls: Vec<Pidl> = paths.iter().map(|p| parse(p)).collect::<Result<_, _>>()?;
    let first = pidls
        .first()
        .ok_or_else(|| CoreError::InvalidPath(String::new()))?;
    let what = paths.first().map_or("", String::as_str);
    // SAFETY: `first.0` is a valid absolute PIDL; the parent folder is returned as IShellFolder.
    let parent: IShellFolder =
        unsafe { SHBindToParent(first.0, None) }.map_err(|e| win(&e, what))?;
    // SAFETY: Child IDs point into PIDLs that stay alive (in `pidls`) for this call.
    let children: Vec<*const ITEMIDLIST> = pidls
        .iter()
        .map(|p| unsafe { ILFindLastID(p.0) }.cast_const())
        .collect();
    // SAFETY: `children` are relative to `parent` and outlive the call.
    unsafe { parent.GetUIObjectOf(owner, &children, None) }.map_err(|e| win(&e, what))
}

/// Folder background menu (New, Paste, View, Properties, …) for `dir`.
pub fn for_background(owner: HWND, dir: &str) -> Result<IContextMenu, CoreError> {
    let pidl = parse(dir)?;
    // SAFETY: Desktop folder is the root; binding to an absolute PIDL yields the folder.
    unsafe {
        let desktop = SHGetDesktopFolder().map_err(|e| win(&e, dir))?;
        let folder: IShellFolder = desktop
            .BindToObject(pidl.0, None)
            .map_err(|e| win(&e, dir))?;
        folder.CreateViewObject(owner).map_err(|e| win(&e, dir))
    }
}

struct Menu(HMENU);

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: Destroying the popup menu we created, once.
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

fn populate(menu: &IContextMenu, extended: bool) -> Result<Menu, CoreError> {
    // SAFETY: Creating an empty popup menu owned by `Menu`.
    let hmenu = Menu(unsafe { CreatePopupMenu() }.map_err(|e| win(&e, "menu"))?);
    let flags = CMF_NORMAL | CMF_EXPLORE | if extended { CMF_EXTENDEDVERBS } else { 0 };
    // SAFETY: Handler fills our menu with command ids in FIRST_CMD..=LAST_CMD.
    unsafe { menu.QueryContextMenu(hmenu.0, 0, FIRST_CMD, LAST_CMD, flags) }
        .ok()
        .map_err(|e| win(&e, "QueryContextMenu"))?;
    Ok(hmenu)
}

/// Opens the shell's Properties dialog for `paths` (one or many; modeless).
pub fn properties(owner: HWND, paths: &[String]) -> Result<(), CoreError> {
    let data: windows::Win32::System::Com::IDataObject = ui_object(owner, paths)?;
    // SAFETY: A live shell data object for existing items; the dialog runs on its own.
    unsafe { windows::Win32::UI::Shell::SHMultiFileProperties(&data, 0) }
        .map_err(|e| win(&e, "Properties"))
}

/// Runs the shell verb `verb` (e.g. "Windows.ModernShare") on items in `dir`.
pub fn invoke_verb(owner: HWND, dir: &str, names: &[String], verb: &str) -> Result<(), CoreError> {
    let menu = for_items(owner, dir, names)?;
    let _hmenu = populate(&menu, false)?;
    let ansi: Vec<u8> = verb.bytes().chain(std::iter::once(0)).collect();
    let wide = to_wide_z(verb);
    let info = CMINVOKECOMMANDINFOEX {
        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: CMIC_MASK_UNICODE,
        hwnd: owner,
        lpVerb: PCSTR(ansi.as_ptr()),
        lpVerbW: PCWSTR(wide.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` is a correctly sized EX struct; the verb strings outlive the call.
    unsafe { menu.InvokeCommand((&raw const info).cast::<CMINVOKECOMMANDINFO>()) }
        .map_err(|e| win(&e, verb))
}

/// Returns `true` when the shell context menu for `names` in `dir` exposes `verb` (e.g. `pintostartscreen`).
pub fn has_verb(owner: HWND, dir: &str, names: &[String], verb: &str) -> bool {
    let Ok(menu) = for_items(owner, dir, names) else {
        return false;
    };
    let Ok(hmenu) = populate(&menu, false) else {
        return false;
    };
    use windows::Win32::UI::Shell::GCS_VERBW;
    use windows::Win32::UI::WindowsAndMessaging::{GetMenuItemID, MENUITEMINFOW};
    // SAFETY: Iterates populated HMENU owned by `hmenu`.
    let count = unsafe { GetMenuItemCount(Some(hmenu.0)) };
    for pos in 0..count {
        // SAFETY: Queries command ID at `pos` within valid menu bounds.
        let id = unsafe { GetMenuItemID(hmenu.0, pos) };
        if id == u32::MAX || id < FIRST_CMD {
            continue;
        }
        let mut buf = [0u16; 128];
        // SAFETY: Queries canonical wide verb name into our stack buffer.
        if unsafe {
            menu.GetCommandString(
                (id - FIRST_CMD) as usize,
                GCS_VERBW,
                None,
                windows::core::PSTR(buf.as_mut_ptr().cast()),
                buf.len() as u32,
            )
        }
        .is_ok()
        {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            if String::from_utf16_lossy(&buf[..len]).eq_ignore_ascii_case(verb) {
                return true;
            }
        }
    }
    let _ = MENUITEMINFOW::default();
    false
}

/// Number of top-level entries a menu produces (diagnostics/tests).
pub fn item_count(menu: &IContextMenu) -> Result<i32, CoreError> {
    let hmenu = populate(menu, false)?;
    // SAFETY: Reading our own populated menu.
    Ok(unsafe { GetMenuItemCount(Some(hmenu.0)) })
}

/// What the user picked from a shell menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    Nothing,
    /// A shell command ran.
    Shell,
    /// One of the caller's `extra` items (its id).
    Extra(u32),
}

/// Puts the caller's items (ids below 0x100) on top, followed by a separator.
fn insert_extra(hmenu: HMENU, extra: &[(u32, &str)]) {
    for (pos, &(id, label)) in extra.iter().enumerate() {
        let wide = to_wide_z(label);
        // SAFETY: Inserting a string item into our own menu; `wide` outlives the call.
        let _ = unsafe {
            InsertMenuW(
                hmenu,
                pos as u32,
                MF_BYPOSITION | MF_STRING,
                id as usize,
                PCWSTR(wide.as_ptr()),
            )
        };
    }
    if !extra.is_empty() {
        // SAFETY: Separator item in our own menu.
        let _ = unsafe {
            InsertMenuW(
                hmenu,
                extra.len() as u32,
                MF_BYPOSITION | MF_SEPARATOR,
                0,
                PCWSTR::null(),
            )
        };
    }
}

/// Outcome of showing the shell context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShowOutcome {
    pub picked: Picked,
    pub slow_query_ms: Option<u64>,
}

const SLOW_QUERY_THRESHOLD: std::time::Duration = std::time::Duration::from_millis(1000);

fn slow_query_ms(elapsed: std::time::Duration, threshold: std::time::Duration) -> Option<u64> {
    (elapsed > threshold).then_some(u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
}

/// Shows `menu` at screen point `at` with the caller's `extra` items on top, and runs the
/// chosen shell command. `tracking` receives the menu before tracking starts and `None` once
/// it ends.
pub fn show(
    owner: HWND,
    menu: &IContextMenu,
    at: POINT,
    extended: bool,
    extra: &[(u32, &str)],
    tracking: impl Fn(Option<&IContextMenu>),
) -> Result<ShowOutcome, CoreError> {
    debug_assert!(extra.iter().all(|&(id, _)| id > 0 && id < FIRST_CMD));
    let started = std::time::Instant::now();
    let hmenu = populate(menu, extended)?;
    let slow = slow_query_ms(started.elapsed(), SLOW_QUERY_THRESHOLD);
    insert_extra(hmenu.0, extra);
    tracking(Some(menu));
    // SAFETY: Modal menu loop on the owner thread; returns the chosen id (0 = cancelled).
    let cmd = unsafe {
        TrackPopupMenuEx(
            hmenu.0,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            at.x,
            at.y,
            owner,
            None,
        )
    }
    .0 as u32;
    tracking(None);
    if cmd == 0 {
        return Ok(ShowOutcome {
            picked: Picked::Nothing,
            slow_query_ms: slow,
        });
    }
    if cmd < FIRST_CMD {
        return Ok(ShowOutcome {
            picked: Picked::Extra(cmd),
            slow_query_ms: slow,
        });
    }
    let offset = (cmd - FIRST_CMD) as usize;
    let info = CMINVOKECOMMANDINFOEX {
        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE,
        hwnd: owner,
        // MAKEINTRESOURCE: the verb is passed as an integer offset in the pointer field.
        lpVerb: PCSTR(offset as *const u8),
        lpVerbW: PCWSTR(offset as *const u16),
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: at,
        ..Default::default()
    };
    // SAFETY: `info` is a correctly sized EX struct passed through the base pointer type.
    unsafe { menu.InvokeCommand((&raw const info).cast::<CMINVOKECOMMANDINFO>()) }
        .map_err(|e| win(&e, "InvokeCommand"))?;
    Ok(ShowOutcome {
        picked: Picked::Shell,
        slow_query_ms: slow,
    })
}

/// Forwards menu messages to owner-drawn shell submenus. Returns the result when handled.
pub fn handle_menu_msg(
    menu: &IContextMenu,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    let menu3: IContextMenu3 = menu.cast().ok()?;
    let mut result = LRESULT(0);
    // SAFETY: Forwarding a message received by the owner window during tracking.
    unsafe { menu3.HandleMenuMsg2(msg, wparam, lparam, Some(&raw mut result)) }.ok()?;
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::{for_background, for_items, item_count, slow_query_ms};
    use std::time::Duration;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    #[test]
    fn slow_query_threshold_flags_only_above_limit() {
        let limit = Duration::from_millis(1000);
        assert_eq!(slow_query_ms(Duration::from_millis(150), limit), None);
        assert_eq!(slow_query_ms(limit, limit), None);
        assert_eq!(
            slow_query_ms(Duration::from_millis(1250), limit),
            Some(1250)
        );
    }

    #[test]
    fn builds_item_and_background_menus() {
        // SAFETY: Test thread initializes its own STA.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), b"x").unwrap();
        std::fs::write(dir.path().join("b.txt"), b"y").unwrap();
        let d = dir.path().to_string_lossy().into_owned();
        let items =
            for_items(HWND::default(), &d, &["a.txt".into(), "b.txt".into()]).expect("item menu");
        assert!(item_count(&items).unwrap() > 0);
        let bg = for_background(HWND::default(), &d).expect("background menu");
        assert!(item_count(&bg).unwrap() > 0);
        assert!(for_items(HWND::default(), &d, &[]).is_err());
    }
}
