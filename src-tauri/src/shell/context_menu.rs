use crate::error::AppError;
use crate::fs::list::to_wide_z;
use crate::model::{ContextMenuLabels, ContextMenuResult};
use crate::shell::clipboard::write_clipboard_text_sync;
use crate::shell::context_menu_win::{
    bind_shell_context_menu, create_helper_window, insert_menu_item, insert_separator,
    strip_extended_prefix, ActiveMenuHandlers, PopupMenuGuard, UserDataGuard,
};
use crate::shell::open::open_terminal_in_dir;
use crate::shell::sta::ComGuard;
use std::mem::size_of;
use std::path::Path;
use std::thread;
use std::time::Duration;
use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    IContextMenu, CMF_EXPLORE, CMF_NORMAL, CMIC_MASK_PTINVOKE, CMINVOKECOMMANDINFO,
    CMINVOKECOMMANDINFOEX, SEE_MASK_UNICODE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetMenuItemCount, PostMessageW, SetForegroundWindow, SetWindowLongPtrW,
    TrackPopupMenuEx, GWLP_USERDATA, SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
};

const CMD_COPY_PATH: usize = 1;
const CMD_OPEN_TERMINAL: usize = 2;
const CMD_TOGGLE_PIN: usize = 3;
const CMD_NEW_FOLDER: usize = 4;
const SHELL_CMD_FIRST: u32 = 100;
const SHELL_CMD_LAST: u32 = 0x7FFF;

/// Queries native Windows Shell context menu item count synchronously for testing.
pub fn query_context_menu_count_sync(dir: &str, names: &[String]) -> Result<i32, AppError> {
    let _com = ComGuard::enter();
    let cm = bind_shell_context_menu(dir, names, HWND::default())?;
    let hmenu = PopupMenuGuard::create()?;
    // SAFETY: Populates `hmenu` synchronously from bound `IContextMenu`.
    unsafe {
        cm.QueryContextMenu(
            hmenu.0,
            0,
            SHELL_CMD_FIRST,
            SHELL_CMD_LAST,
            CMF_NORMAL | CMF_EXPLORE,
        )
    }
    .ok()
    .map_err(|e| AppError::Internal(e.to_string()))?;
    // SAFETY: `hmenu.0` is a valid popup menu handle on this thread.
    Ok(unsafe { GetMenuItemCount(Some(hmenu.0)) })
}

fn prepend_custom_items(
    hmenu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    names: &[String],
    can_pin: bool,
    is_pinned: bool,
    labels: &ContextMenuLabels,
) {
    let mut pos = 0u32;
    if names.is_empty() {
        insert_menu_item(hmenu, pos, CMD_NEW_FOLDER, &labels.new_folder);
        pos += 1;
    }
    insert_menu_item(hmenu, pos, CMD_COPY_PATH, &labels.copy_path);
    pos += 1;
    insert_menu_item(hmenu, pos, CMD_OPEN_TERMINAL, &labels.open_terminal);
    pos += 1;
    if can_pin {
        let pin_label = if is_pinned {
            &labels.unpin_folder
        } else {
            &labels.pin_folder
        };
        insert_menu_item(hmenu, pos, CMD_TOGGLE_PIN, pin_label);
        pos += 1;
    }
    insert_separator(hmenu, pos);
}

fn join_full_paths(clean_dir: &str, names: &[String]) -> String {
    let base = clean_dir.trim_end_matches('\\');
    if names.is_empty() {
        return clean_dir.to_owned();
    }
    names
        .iter()
        .map(|n| format!("{base}\\{n}"))
        .collect::<Vec<_>>()
        .join("\r\n")
}

pub(crate) fn invoke_shell_verb(
    cm: &IContextMenu,
    hwnd: HWND,
    cmd_offset: usize,
    clean_dir: &str,
    pt: POINT,
) -> Result<(), AppError> {
    let wide_dir = to_wide_z(clean_dir);
    let cmi = CMINVOKECOMMANDINFOEX {
        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
        hwnd,
        lpVerb: PCSTR(cmd_offset as *const u8),
        lpVerbW: PCWSTR(cmd_offset as *const u16),
        lpDirectory: PCSTR::null(),
        lpDirectoryW: PCWSTR(wide_dir.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: pt,
        ..Default::default()
    };
    // SAFETY: `CMINVOKECOMMANDINFOEX` starts with a matching `CMINVOKECOMMANDINFO` layout and `cbSize`.
    match unsafe { cm.InvokeCommand((&raw const cmi).cast::<CMINVOKECOMMANDINFO>()) } {
        Ok(()) => Ok(()),
        Err(e) => {
            let raw = e.code().0 as u32;
            let win32 = if (raw & 0xFFFF_0000) == 0x8007_0000 {
                raw & 0xFFFF
            } else {
                raw
            };
            if win32 == ERROR_CANCELLED.0 {
                return Ok(());
            }
            Err(AppError::from_win32_code(raw, clean_dir))
        }
    }
}

struct MenuRequest {
    dir: String,
    names: Vec<String>,
    x: i32,
    y: i32,
    is_pinned: bool,
    labels: ContextMenuLabels,
}

fn run_context_menu_sta(
    req: MenuRequest,
    ready_tx: tokio::sync::oneshot::Sender<Result<(), AppError>>,
) -> Result<ContextMenuResult, AppError> {
    let _com = ComGuard::enter();
    let helper = match create_helper_window(false) {
        Ok(h) => h,
        Err(e) => {
            let _ = ready_tx.send(Err(e));
            return Ok(ContextMenuResult {
                action: None,
                target: None,
                invoked_native: false,
            });
        }
    };

    let clean_dir = strip_extended_prefix(&req.dir);
    let cm = bind_shell_context_menu(&clean_dir, &req.names, helper.hwnd());
    let hmenu = PopupMenuGuard::create();
    let (cm, hmenu) = match (cm, hmenu) {
        (Ok(c), Ok(m)) => {
            // SAFETY: Queries native Shell items within STA setup before releasing the 3s guard.
            if let Err(e) = unsafe {
                c.QueryContextMenu(
                    m.0,
                    0,
                    SHELL_CMD_FIRST,
                    SHELL_CMD_LAST,
                    CMF_NORMAL | CMF_EXPLORE,
                )
            }
            .ok()
            {
                let err = AppError::Internal(e.to_string());
                let _ = ready_tx.send(Err(err));
                return Ok(ContextMenuResult {
                    action: None,
                    target: None,
                    invoked_native: false,
                });
            }
            (c, m)
        }
        (Err(e), _) | (_, Err(e)) => {
            let _ = ready_tx.send(Err(e));
            return Ok(ContextMenuResult {
                action: None,
                target: None,
                invoked_native: false,
            });
        }
    };

    let pin_target = if req.names.is_empty() {
        Some(clean_dir.clone())
    } else if req.names.len() == 1 {
        let single = format!("{}\\{}", clean_dir.trim_end_matches('\\'), req.names[0]);
        Path::new(&single).is_dir().then_some(single)
    } else {
        None
    };

    prepend_custom_items(
        hmenu.0,
        &req.names,
        pin_target.is_some(),
        req.is_pinned,
        &req.labels,
    );
    let _ = ready_tx.send(Ok(()));

    let mut pt = POINT { x: req.x, y: req.y };
    // SAFETY: Updates cursor coordinates in screen space matching user right-click location.
    let _ = unsafe { GetCursorPos(&raw mut pt) };

    let handlers = ActiveMenuHandlers {
        cm2: cm.cast().ok(),
        cm3: cm.cast().ok(),
    };
    let _user_data = UserDataGuard(helper.hwnd());
    // SAFETY: Sets live pointer for helper wndproc during `TrackPopupMenuEx`; cleared on drop.
    unsafe {
        SetWindowLongPtrW(helper.hwnd(), GWLP_USERDATA, (&raw const handlers) as isize);
        let _ = SetForegroundWindow(helper.hwnd());
    }
    // SAFETY: Blocking popup loop isolated to dedicated context-menu STA thread.
    let picked = unsafe {
        TrackPopupMenuEx(
            hmenu.0,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            pt.x,
            pt.y,
            helper.hwnd(),
            None,
        )
    };
    // SAFETY: Standard Win32 post-menu message flush.
    let _ = unsafe { PostMessageW(Some(helper.hwnd()), WM_NULL, WPARAM(0), LPARAM(0)) };

    let cmd = picked.0 as usize;
    if cmd == 0 {
        return Ok(ContextMenuResult {
            action: None,
            target: None,
            invoked_native: false,
        });
    }
    match cmd {
        CMD_COPY_PATH => {
            write_clipboard_text_sync(&join_full_paths(&clean_dir, &req.names))?;
            Ok(ContextMenuResult {
                action: None,
                target: None,
                invoked_native: false,
            })
        }
        CMD_OPEN_TERMINAL => {
            let term_dir = pin_target.unwrap_or_else(|| clean_dir.clone());
            open_terminal_in_dir(&term_dir)?;
            Ok(ContextMenuResult {
                action: None,
                target: None,
                invoked_native: false,
            })
        }
        CMD_TOGGLE_PIN => Ok(ContextMenuResult {
            action: Some("togglePin".to_owned()),
            target: pin_target,
            invoked_native: false,
        }),
        CMD_NEW_FOLDER => Ok(ContextMenuResult {
            action: Some("newFolder".to_owned()),
            target: Some(clean_dir),
            invoked_native: false,
        }),
        id if id >= SHELL_CMD_FIRST as usize => {
            invoke_shell_verb(
                &cm,
                helper.hwnd(),
                id - SHELL_CMD_FIRST as usize,
                &clean_dir,
                pt,
            )?;
            Ok(ContextMenuResult {
                action: None,
                target: None,
                invoked_native: true,
            })
        }
        _ => Ok(ContextMenuResult {
            action: None,
            target: None,
            invoked_native: false,
        }),
    }
}

/// Shows the native Windows context menu on a dedicated STA thread.
pub async fn show_context_menu(
    dir: String,
    names: Vec<String>,
    x: i32,
    y: i32,
    is_pinned: bool,
    labels: ContextMenuLabels,
) -> Result<ContextMenuResult, AppError> {
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let (result_tx, result_rx) = tokio::sync::oneshot::channel();
    let req = MenuRequest {
        dir,
        names,
        x,
        y,
        is_pinned,
        labels,
    };

    thread::Builder::new()
        .name("luna-context-menu".to_owned())
        .spawn(move || {
            let res = run_context_menu_sta(req, ready_tx);
            let _ = result_tx.send(res);
        })
        .map_err(|e| AppError::Internal(e.to_string()))?;

    match tokio::time::timeout(Duration::from_secs(8), ready_rx).await {
        Ok(Ok(Ok(()))) => {}
        Ok(Ok(Err(e))) => return Err(e),
        Ok(Err(_)) => return Err(AppError::Internal("Context menu worker exited".into())),
        Err(_) => return Err(AppError::Timeout("context_menu".into())),
    }

    result_rx
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
}
