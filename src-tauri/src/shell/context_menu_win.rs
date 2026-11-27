use crate::error::AppError;
use crate::fs::list::to_wide_z;
use std::sync::Once;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IContextMenu, IContextMenu2, IContextMenu3, IShellFolder, SHBindToObject, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetWindowLongPtrW, InsertMenuW, RegisterClassW, SetWindowLongPtrW, GWLP_USERDATA, HMENU,
    HWND_MESSAGE, MF_BYPOSITION, MF_SEPARATOR, MF_STRING, WM_DRAWITEM, WM_INITMENUPOPUP,
    WM_MEASUREITEM, WM_MENUCHAR, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

static REGISTER_MENU_CLASS: Once = Once::new();
const MENU_HOST_CLASS: PCWSTR = w!("LunaContextMenuHost");

pub(crate) struct PidlGuard(pub *mut ITEMIDLIST);

impl Drop for PidlGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: PIDL pointer was allocated by Shell COM APIs using `CoTaskMemAlloc`.
            unsafe { CoTaskMemFree(Some(self.0.cast())) };
        }
    }
}

pub(crate) struct PopupMenuGuard(pub HMENU);

impl PopupMenuGuard {
    pub fn create() -> Result<Self, AppError> {
        // SAFETY: Creates a native empty popup menu destroyed automatically on drop.
        let hmenu = unsafe { CreatePopupMenu() }.map_err(|e| AppError::Internal(e.to_string()))?;
        Ok(Self(hmenu))
    }
}

impl Drop for PopupMenuGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was created by `CreatePopupMenu` and belongs exclusively to this guard.
            let _ = unsafe { DestroyMenu(self.0) };
        }
    }
}

pub(crate) struct ActiveMenuHandlers {
    pub cm2: Option<IContextMenu2>,
    pub cm3: Option<IContextMenu3>,
}

pub(crate) struct HelperWindowGuard(pub HWND);

impl HelperWindowGuard {
    pub fn hwnd(&self) -> HWND {
        self.0
    }
}

impl Drop for HelperWindowGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Clears user data pointer before destroying helper window on owning STA thread.
            unsafe {
                let _ = SetWindowLongPtrW(self.0, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.0);
            }
        }
    }
}

pub(crate) struct UserDataGuard(pub HWND);

impl Drop for UserDataGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Resets `GWLP_USERDATA` before stack `ActiveMenuHandlers` drops.
            unsafe {
                let _ = SetWindowLongPtrW(self.0, GWLP_USERDATA, 0);
            }
        }
    }
}

// SAFETY: Win32 `WNDPROC` callback invoked on the thread owning `hwnd`; `GWLP_USERDATA` is guarded by `UserDataGuard`.
unsafe extern "system" fn menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if matches!(
        msg,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
    ) {
        // SAFETY: While `TrackPopupMenuEx` runs, `GWLP_USERDATA` points to live `ActiveMenuHandlers`.
        let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const ActiveMenuHandlers;
        // SAFETY: Non-null `GWLP_USERDATA` points to stack-pinned `ActiveMenuHandlers` cleared on scope exit.
        if let Some(handlers) = unsafe { ptr.as_ref() } {
            if let Some(cm3) = &handlers.cm3 {
                let mut res = LRESULT(0);
                // SAFETY: Forwarding menu messages on STA thread keeps submenus & icons responsive.
                if unsafe { cm3.HandleMenuMsg2(msg, wparam, lparam, Some(&raw mut res)) }.is_ok() {
                    return if msg == WM_MENUCHAR { res } else { LRESULT(0) };
                }
            }
            if let Some(cm2) = &handlers.cm2 {
                // SAFETY: Fallback forwarding for `IContextMenu2` shell extensions.
                if unsafe { cm2.HandleMenuMsg(msg, wparam, lparam) }.is_ok() {
                    return LRESULT(0);
                }
            }
        }
    }
    // SAFETY: Standard fallback window procedure for unhandled messages.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub(crate) fn create_helper_window(message_only: bool) -> Result<HelperWindowGuard, AppError> {
    // SAFETY: `None` retrieves the current executable module instance handle.
    let hmodule = unsafe { GetModuleHandleW(None) };
    let hmodule = hmodule.map_err(|e| AppError::Internal(e.to_string()))?;
    let hinstance = HINSTANCE(hmodule.0);

    REGISTER_MENU_CLASS.call_once(|| {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(menu_wnd_proc),
            hInstance: hinstance,
            lpszClassName: MENU_HOST_CLASS,
            ..Default::default()
        };
        // SAFETY: Class definition and static name stay valid for process lifetime.
        unsafe { RegisterClassW(&raw const wc) };
    });

    // Avoid passing Tauri's main UI HWND across threads: `HWND_MESSAGE` isolates message-only
    // hosting, while an unowned `WS_POPUP | WS_EX_TOOLWINDOW` provides a valid top-level STA HWND
    // for `TrackPopupMenuEx` and `IContextMenu::InvokeCommand` without cross-thread UI deadlocks.
    let parent = message_only.then_some(HWND_MESSAGE);
    // SAFETY: Creates an invisible tool helper window on the current STA thread to host shell calls.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            MENU_HOST_CLASS,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            parent,
            None,
            Some(hinstance),
            None,
        )
    }
    .map_err(|e| AppError::Internal(e.to_string()))?;

    Ok(HelperWindowGuard(hwnd))
}

pub(crate) fn strip_extended_prefix(raw: &str) -> String {
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.to_owned()
    }
}

pub(crate) fn bind_shell_context_menu(
    dir: &str,
    names: &[String],
    hwnd: HWND,
) -> Result<IContextMenu, AppError> {
    let clean_dir = strip_extended_prefix(dir);
    let wide_dir = to_wide_z(&clean_dir);
    let mut raw_dir_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `wide_dir` is NUL-terminated UTF-16 and `raw_dir_pidl` receives an allocated PIDL.
    unsafe {
        SHParseDisplayName(
            PCWSTR(wide_dir.as_ptr()),
            None,
            &raw mut raw_dir_pidl,
            0,
            None,
        )
    }
    .map_err(|e| AppError::from_win32_code(e.code().0 as u32, dir))?;
    let dir_pidl = PidlGuard(raw_dir_pidl);

    // SAFETY: `dir_pidl.0` is a valid parent PIDL bound to `IShellFolder`.
    let folder: IShellFolder = unsafe { SHBindToObject(None, dir_pidl.0, None) }
        .map_err(|e| AppError::from_win32_code(e.code().0 as u32, dir))?;

    if names.is_empty() {
        // SAFETY: Obtains folder background `IContextMenu` associated with `hwnd`.
        return unsafe { folder.CreateViewObject(hwnd) }
            .map_err(|e| AppError::from_win32_code(e.code().0 as u32, dir));
    }

    let mut guards: Vec<PidlGuard> = Vec::with_capacity(names.len());
    let mut raw_ptrs: Vec<*const ITEMIDLIST> = Vec::with_capacity(names.len());
    for name in names {
        let wide_name = to_wide_z(name);
        let mut child_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        let mut attrs = 0u32;
        // SAFETY: Parses immediate child leaf name relative to `folder`.
        unsafe {
            folder.ParseDisplayName(
                hwnd,
                None,
                PCWSTR(wide_name.as_ptr()),
                None,
                &raw mut child_pidl,
                &raw mut attrs,
            )
        }
        .map_err(|e| AppError::from_win32_code(e.code().0 as u32, name))?;
        raw_ptrs.push(child_pidl);
        guards.push(PidlGuard(child_pidl));
    }

    // SAFETY: Requests `IContextMenu` for `raw_ptrs` relative child PIDLs inside `folder`.
    let cm: IContextMenu = unsafe { folder.GetUIObjectOf(hwnd, &raw_ptrs, None) }
        .map_err(|e| AppError::from_win32_code(e.code().0 as u32, dir))?;
    drop(guards);
    Ok(cm)
}

pub(crate) fn insert_menu_item(hmenu: HMENU, pos: u32, id: usize, label: &str) {
    let wide = to_wide_z(label);
    // SAFETY: Inserts string menu item into `hmenu` owned by current thread.
    let _ = unsafe {
        InsertMenuW(
            hmenu,
            pos,
            MF_BYPOSITION | MF_STRING,
            id,
            PCWSTR(wide.as_ptr()),
        )
    };
}

pub(crate) fn insert_separator(hmenu: HMENU, pos: u32) {
    // SAFETY: Inserts separator menu item into `hmenu`.
    let _ = unsafe { InsertMenuW(hmenu, pos, MF_BYPOSITION | MF_SEPARATOR, 0, PCWSTR::null()) };
}
