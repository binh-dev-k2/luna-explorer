//! Windows Portable Devices (MTP/WPD) UI controller: async device list,
//! progress, cancel, and clipboard state; transfer/edit workers live in `mtp_ops_ctl`.

use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};

use super::*;
use crate::i18n::ts;
use luna_core::wpd_ops::MtpProgress;
use luna_core::wpd_path::{self, MtpDevice};
use luna_core::{wpd, CancelToken};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[path = "mtp_ops_ctl.rs"]
mod ops;

pub(super) const WM_MTP_DEVICES: u32 = WM_APP + 26;
pub(super) const WM_MTP_PROGRESS: u32 = WM_APP + 27;
pub(super) const WM_MTP_OPEN_READY: u32 = WM_APP + 28;

pub(super) enum MtpProgMsg {
    Progress(MtpProgress),
    Done {
        copied: usize,
        dst_dir: String,
        err: Option<String>,
    },
}

pub(super) struct MtpTransfer {
    pub done: usize,
    pub total: usize,
    pub current: String,
    pub cancel: CancelToken,
}

pub(super) struct MtpState {
    pub devices: Vec<MtpDevice>,
    pub clipboard: Option<(String, Vec<Vec<String>>)>,
    pub transfer: Option<MtpTransfer>,
    dev_tx: Sender<Vec<MtpDevice>>,
    dev_rx: Receiver<Vec<MtpDevice>>,
    pub(super) prog_tx: Sender<MtpProgMsg>,
    prog_rx: Receiver<MtpProgMsg>,
    pub(super) open_tx: Sender<std::result::Result<String, String>>,
    open_rx: Receiver<std::result::Result<String, String>>,
}

impl MtpState {
    pub fn new() -> Self {
        let (dev_tx, dev_rx) = channel();
        let (prog_tx, prog_rx) = channel();
        let (open_tx, open_rx) = channel();
        Self {
            devices: Vec::new(),
            clipboard: None,
            transfer: None,
            dev_tx,
            dev_rx,
            prog_tx,
            prog_rx,
            open_tx,
            open_rx,
        }
    }
}

pub(super) fn post_msg(hwnd: usize, msg: u32) {
    // SAFETY: Posting custom `WM_APP` wakeups to our live main window from WPD workers.
    let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut c_void)), msg, WPARAM(0), LPARAM(0)) };
}

impl App {
    pub(super) fn is_mtp_view(&self) -> bool {
        wpd_path::is_mtp_path(&self.model.path)
    }

    pub(super) fn mtp_refresh_devices(&self) {
        let tx = self.mtp.dev_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let devs = wpd::list_devices();
            let _ = tx.send(devs);
            post_msg(hwnd, WM_MTP_DEVICES);
        });
    }

    pub(super) fn on_mtp_devices(&mut self) -> Result<()> {
        let Some(devs) = self.mtp.dev_rx.try_iter().last() else {
            return Ok(());
        };
        self.mtp.devices = devs;
        if let Some((dev_id, _)) = wpd_path::parse_mtp_path(&self.model.path) {
            if !self.mtp.devices.iter().any(|d| d.id == dev_id) {
                self.flash = Some(ts("Portable device disconnected").to_owned());
                self.navigate(HOME.to_owned(), false);
            }
        }
        self.rebuild_sidebar();
        self.paint_sidebar()?;
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    pub(super) fn on_mtp_progress(&mut self) -> Result<()> {
        let mut finished = false;
        while let Ok(msg) = self.mtp.prog_rx.try_recv() {
            match msg {
                MtpProgMsg::Progress(p) => {
                    if let Some(t) = self.mtp.transfer.as_mut() {
                        t.done = p.done;
                        t.total = p.total;
                        t.current = p.current;
                    }
                    self.dirty_status = true;
                }
                MtpProgMsg::Done {
                    copied,
                    dst_dir,
                    err,
                } => {
                    let was_cancelled = self
                        .mtp
                        .transfer
                        .as_ref()
                        .is_some_and(|t| t.cancel.is_cancelled());
                    self.mtp.transfer = None;
                    finished = true;
                    if dst_dir.eq_ignore_ascii_case(&self.model.path) {
                        self.reload(None);
                    }
                    self.flash = Some(if let Some(e) = err {
                        e
                    } else if was_cancelled {
                        ts("Cancelled").to_owned()
                    } else {
                        format!("{} ({copied})", ts("Copied"))
                    });
                    self.dirty_status = true;
                    self.dirty_chrome = true;
                }
            }
        }
        if finished || self.dirty_status {
            self.request_frame();
        }
        Ok(())
    }

    pub(super) fn on_mtp_open_ready(&mut self) -> Result<()> {
        let Some(res) = self.mtp.open_rx.try_iter().last() else {
            return Ok(());
        };
        match res {
            Ok(temp_path) => {
                self.open_default_file(&temp_path);
                self.flash = Some(ts("Opened read-only copy from device").to_owned());
            }
            Err(e) => {
                self.flash = Some(e);
            }
        }
        self.dirty_status = true;
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    pub(super) fn mtp_transfer_status(&self) -> Option<String> {
        let t = self.mtp.transfer.as_ref()?;
        Some(format!(
            "{} {} ({}/{}) \u{2022} {}",
            ts("Transferring"),
            t.current,
            t.done,
            t.total,
            ts("Esc to cancel")
        ))
    }

    pub(super) fn mtp_cancel_transfer(&mut self) -> bool {
        let Some(t) = &self.mtp.transfer else {
            return false;
        };
        t.cancel.cancel();
        self.flash = Some(ts("Cancelling\u{2026}").to_owned());
        self.dirty_status = true;
        true
    }

    pub(super) fn mtp_selected_segs(&self) -> Option<(String, Vec<Vec<String>>)> {
        let paths = self.selected_paths();
        let mut dev = String::new();
        let mut items = Vec::new();
        for p in paths {
            if let Some((d, segs)) = wpd_path::parse_mtp_path(&p) {
                if segs.is_empty() {
                    continue;
                }
                if dev.is_empty() {
                    dev = d;
                }
                items.push(segs);
            }
        }
        (!dev.is_empty() && !items.is_empty()).then_some((dev, items))
    }

    pub(super) fn mtp_copy_selected(&mut self) {
        let Some((dev_id, items)) = self.mtp_selected_segs() else {
            return;
        };
        let n = items.len();
        self.mtp.clipboard = Some((dev_id, items));
        self.flash = Some(format!("{} {n} item(s)", ts("Copied")));
        self.dirty_chrome = true;
    }
}
