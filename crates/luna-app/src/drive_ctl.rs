//! Drive info preview, safe eject, Format (`SHFormatDrive`), AutoPlay, BitLocker unlock, and network drives.

use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};

use super::confirm_ctl::{ConfirmAction, ConfirmBtn, ConfirmDialog, ConfirmMsg};
use super::*;
use crate::i18n::ts;
use luna_core::drive_eject::{eject_drive, format_in_use_message, EjectOutcome};
use luna_core::drive_info::{
    format_drive, open_autoplay, query_drive_details, unlock_bitlocker, DriveDetails,
};
use luna_core::netdrive::{
    connect_interactive, disconnect_drive, set_network_drive_label, DisconnectOutcome,
};
use luna_core::places::DriveKind;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub(super) const WM_DRIVE_INFO: u32 = WM_APP + 30;
pub(super) const WM_DRIVE_OP: u32 = WM_APP + 31;

pub(super) struct DriveInfoMsg {
    pub root: String,
    pub details: DriveDetails,
}

pub(super) struct DriveOpMsg {
    pub message: Option<String>,
    pub refresh_drives: bool,
    pub navigate_to: Option<String>,
}

pub(super) struct DriveCtlState {
    pub info: Option<DriveDetails>,
    info_tx: Sender<DriveInfoMsg>,
    info_rx: Receiver<DriveInfoMsg>,
    op_tx: Sender<DriveOpMsg>,
    op_rx: Receiver<DriveOpMsg>,
}

impl DriveCtlState {
    pub fn new() -> Self {
        let (info_tx, info_rx) = channel();
        let (op_tx, op_rx) = channel();
        Self {
            info: None,
            info_tx,
            info_rx,
            op_tx,
            op_rx,
        }
    }
}

impl App {
    /// Opens Drive Info panel inside Preview Pane (works from Home and drive context menus).
    pub(super) fn open_drive_info(&mut self, root: &str) -> Result<()> {
        let root = luna_core::drive_info::normalize_root(root);
        self.preview_open = true;
        self.preview_for = None;
        self.stop_media_player();
        let tx = self.view2.drive.info_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: PropertyStore lookup requires initialized STA COM on this worker thread.
            let com =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            let details = query_drive_details(&root);
            if com.is_ok() {
                // SAFETY: Balances CoInitializeEx.
                unsafe { CoUninitialize() };
            }
            let _ = tx.send(DriveInfoMsg { root, details });
            // SAFETY: Wakes UI thread when drive metadata arrives.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_DRIVE_INFO,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
        self.apply_preview_layout()?;
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    pub(super) fn on_drive_info_ready(&mut self) -> Result<()> {
        while let Ok(msg) = self.view2.drive.info_rx.try_recv() {
            self.view2.drive.info = Some(msg.details);
            let _ = msg.root;
        }
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    pub(super) fn on_drive_op_done(&mut self) -> Result<()> {
        let mut refresh = false;
        let mut nav = None;
        while let Ok(msg) = self.view2.drive.op_rx.try_recv() {
            if let Some(m) = msg.message {
                self.flash = Some(m);
                self.dirty_status = true;
            }
            refresh |= msg.refresh_drives;
            if msg.navigate_to.is_some() {
                nav = msg.navigate_to;
            }
        }
        if refresh {
            self.refresh_drives_and_home();
            if let Some(info) = self.view2.drive.info.as_ref().map(|d| d.root.clone()) {
                let _ = self.open_drive_info(&info);
            }
        }
        if let Some(p) = nav {
            self.navigate(p, false);
        }
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    pub(super) fn spawn_drive_op<F>(&self, f: F)
    where
        F: FnOnce(HWND) -> DriveOpMsg + Send + 'static,
    {
        let tx = self.view2.drive.op_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: STA COM apartment for Shell / WNet / Property dialogs on worker thread.
            let com =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            let owner = HWND(hwnd as *mut c_void);
            let res = f(owner);
            if com.is_ok() {
                // SAFETY: Balances CoInitializeEx.
                unsafe { CoUninitialize() };
            }
            let _ = tx.send(res);
            // SAFETY: Notifies UI thread that background drive task finished.
            let _ = unsafe { PostMessageW(Some(owner), WM_DRIVE_OP, WPARAM(0), LPARAM(0)) };
        });
    }

    pub(super) fn eject_drive_cmd(&mut self, root: String, kind: DriveKind) {
        self.flash = Some(ts("Ejecting\u{2026}").to_owned());
        self.dirty_status = true;
        self.spawn_drive_op(move |_| {
            let msg = match eject_drive(&root, kind) {
                EjectOutcome::Ejected => format!("{}: {root}", ts("Safe to remove")),
                EjectOutcome::InUse { blockers } => format_in_use_message(&root, &blockers),
                EjectOutcome::NotSupported => ts("Drive cannot be ejected").to_owned(),
                EjectOutcome::Failed(e) => e,
            };
            DriveOpMsg {
                message: Some(msg),
                refresh_drives: true,
                navigate_to: None,
            }
        });
    }

    pub(super) fn format_drive_cmd(&mut self, root: String) {
        if luna_core::drive_info::is_system_drive(&root) {
            self.flash = Some(ts("Cannot format system drive").to_owned());
            self.dirty_status = true;
            return;
        }
        self.spawn_drive_op(move |owner| {
            let message = match format_drive(owner, &root) {
                Ok(()) => None,
                Err(e) => Some(e.to_string()),
            };
            DriveOpMsg {
                message,
                refresh_drives: true,
                navigate_to: None,
            }
        });
    }

    pub(super) fn autoplay_drive_cmd(&mut self, root: String) {
        self.spawn_drive_op(move |owner| DriveOpMsg {
            message: open_autoplay(owner, &root).err().map(|e| e.to_string()),
            refresh_drives: false,
            navigate_to: None,
        });
    }

    pub(super) fn unlock_bitlocker_cmd(&mut self, root: String, reopen_folder: Option<String>) {
        self.spawn_drive_op(move |owner| DriveOpMsg {
            message: unlock_bitlocker(owner, &root).err().map(|e| e.to_string()),
            refresh_drives: true,
            navigate_to: reopen_folder,
        });
    }

    pub(super) fn net_signin_cmd(&mut self, path: String) {
        self.spawn_drive_op(move |owner| match connect_interactive(Some(owner), &path) {
            Ok(true) => DriveOpMsg {
                message: Some(ts("Signed in").to_owned()),
                refresh_drives: true,
                navigate_to: Some(path),
            },
            Ok(false) => DriveOpMsg {
                message: None,
                refresh_drives: false,
                navigate_to: None,
            },
            Err(e) => DriveOpMsg {
                message: Some(e.to_string()),
                refresh_drives: false,
                navigate_to: None,
            },
        });
    }

    pub(super) fn net_disconnect_cmd(&mut self, root: String, force: bool, forget: bool) {
        match disconnect_drive(&root, force, forget) {
            Ok(DisconnectOutcome::Disconnected) => {
                self.flash = Some(ts("Network drive disconnected").to_owned());
                self.refresh_drives_and_home();
                self.dirty_status = true;
            }
            Ok(DisconnectOutcome::OpenFiles) => {
                self.view2.confirm = Some(ConfirmDialog {
                    title: "Files are open on this network drive",
                    message: ConfirmMsg::Raw(root.clone()),
                    hint: "Force disconnecting may close open files unsafely.",
                    confirm_label: "Force disconnect",
                    action: ConfirmAction::ForceDisconnectDrive { root, forget },
                    focus: ConfirmBtn::Cancel,
                    hot: None,
                });
                self.dirty_chrome = true;
            }
            Err(e) => {
                self.flash = Some(e.to_string());
                self.dirty_status = true;
            }
        }
        self.request_frame();
    }

    pub(super) fn net_rename_apply(&mut self, root: &str, label: &str) {
        match set_network_drive_label(root, None, label) {
            Ok(()) => {
                self.refresh_drives_and_home();
                self.flash = Some(ts("Network drive renamed").to_owned());
            }
            Err(e) => self.flash = Some(e.to_string()),
        }
        self.dirty_status = true;
        self.dirty_chrome = true;
        self.request_frame();
    }

    fn refresh_drives_and_home(&mut self) {
        self.drives = luna_core::places::drives();
        self.rebuild_sidebar();
        if self.is_home() {
            self.dirty_chrome = true;
            self.request_frame();
        }
    }

    pub(super) fn drive_menu(&mut self, root: String, kind: DriveKind, at: POINT) -> Result<()> {
        use crate::popup_menu::{CustomAction, CustomEntry, CustomItem};
        let sys = luna_core::drive_info::is_system_drive(&root);
        let mut items: Vec<CustomEntry> = vec![
            Some(CustomItem::action(1, "Open", "\u{E8E5}")),
            Some(CustomItem::action(2, "Open in new tab", "\u{E8A7}")),
            Some(CustomItem::action(3, "Drive information", "\u{E946}")),
            None,
        ];
        if luna_core::drive_eject::is_ejectable(kind) {
            items.push(Some(CustomItem::action(4, "Eject", "\u{F847}")));
            items.push(Some(CustomItem::action(5, "Open AutoPlay", "\u{E768}")));
        }
        if kind == DriveKind::Network {
            items.push(Some(CustomItem::action(
                7,
                "Rename network drive\u{2026}",
                "\u{E8AC}",
            )));
            items.push(Some(CustomItem::action(8, "Disconnect", "\u{E8CE}")));
            items.push(Some(CustomItem::danger(
                9,
                "Forget mapped drive",
                "\u{E74D}",
            )));
        } else {
            items.push(Some(CustomItem::action(
                6,
                "Unlock BitLocker\u{2026}",
                "\u{E785}",
            )));
        }
        if !sys && kind != DriveKind::Network && kind != DriveKind::Optical {
            items.push(None);
            items.push(Some(CustomItem::danger(10, "Format\u{2026}", "\u{EDA2}")));
        }
        self.open_custom_menu(at, items, CustomAction::SidebarDrive { root, kind })
    }

    pub(super) fn on_drive_menu(&mut self, root: String, kind: DriveKind, id: u32) -> Result<()> {
        match id {
            1 => self.navigate(root, true),
            2 => self.new_tab(root, true)?,
            3 => self.open_drive_info(&root)?,
            4 => self.eject_drive_cmd(root, kind),
            5 => self.autoplay_drive_cmd(root),
            6 => self.unlock_bitlocker_cmd(root, None),
            7 => {
                let cur = self
                    .drives
                    .iter()
                    .find(|d| d.root.eq_ignore_ascii_case(&root))
                    .map(|d| d.label.clone())
                    .unwrap_or_default();
                self.open_text_prompt(
                    "Rename network drive",
                    &cur,
                    crate::app::text_prompt::PromptKind::RenameNetDrive(root),
                );
            }
            8 => self.net_disconnect_cmd(root, false, false),
            9 => self.net_disconnect_cmd(root, false, true),
            10 => self.format_drive_cmd(root),
            _ => {}
        }
        Ok(())
    }
}
