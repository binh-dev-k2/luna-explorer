//! MTP/WPD background transfer, file extraction, create folder, rename, and delete actions.

use super::{post_msg, MtpProgMsg, MtpTransfer, WM_MTP_OPEN_READY, WM_MTP_PROGRESS};
use crate::app::conflict_ctl::{ConflictRequest, WM_CONFLICT};
use crate::app::{App, WM_OPDONE};
use crate::i18n::ts;
use luna_core::ops::{self, OpOutcome};
use luna_core::wpd_ops;
use luna_core::{clipboard, wpd_path, CancelToken};

impl App {
    pub(in crate::app) fn mtp_open_selected(&mut self, full: String, is_dir: bool) {
        if is_dir {
            self.navigate(full, true);
            return;
        }
        let Some((dev_id, segs)) = wpd_path::parse_mtp_path(&full) else {
            return;
        };
        self.flash = Some(ts("Opening\u{2026}").to_owned());
        self.dirty_status = true;
        let tx = self.mtp.open_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let res = wpd_ops::extract_readonly_temp(&dev_id, &segs).map_err(|e| e.to_string());
            let _ = tx.send(res);
            post_msg(hwnd, WM_MTP_OPEN_READY);
        });
    }

    pub(in crate::app) fn mtp_download_to_pc(
        &mut self,
        dev_id: String,
        items: Vec<Vec<String>>,
        dst_dir: String,
    ) {
        if self.mtp.transfer.is_some() {
            self.flash = Some(ts("Device transfer already in progress").to_owned());
            self.dirty_status = true;
            return;
        }
        let cancel = CancelToken::default();
        self.mtp.transfer = Some(MtpTransfer {
            done: 0,
            total: items.len().max(1),
            current: String::new(),
            cancel: cancel.clone(),
        });
        let ptx = self.mtp.prog_tx.clone();
        let ctx = self.view2.conflict_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let resolve = |info: &ops::ConflictInfo| {
                let (rtx, rrx) = std::sync::mpsc::sync_channel(1);
                if ctx
                    .send(ConflictRequest {
                        info: info.clone(),
                        reply: rtx,
                    })
                    .is_err()
                {
                    return (ops::ConflictChoice::Cancel, false);
                }
                post_msg(hwnd, WM_CONFLICT);
                rrx.recv().unwrap_or((ops::ConflictChoice::Cancel, false))
            };
            let res = wpd_ops::download_from_device(
                &dev_id,
                &items,
                &dst_dir,
                resolve,
                |p| {
                    let _ = ptx.send(MtpProgMsg::Progress(p));
                    post_msg(hwnd, WM_MTP_PROGRESS);
                },
                &cancel,
            );
            let msg = match res {
                Ok(copied) => MtpProgMsg::Done {
                    copied,
                    dst_dir,
                    err: None,
                },
                Err(e) => MtpProgMsg::Done {
                    copied: 0,
                    dst_dir,
                    err: Some(e.to_string()),
                },
            };
            let _ = ptx.send(msg);
            post_msg(hwnd, WM_MTP_PROGRESS);
        });
    }

    pub(in crate::app) fn mtp_upload_from_pc(&mut self, sources: Vec<String>, dst_dir: String) {
        let Some((dev_id, dst_segs)) = wpd_path::parse_mtp_path(&dst_dir) else {
            return;
        };
        if self.mtp.transfer.is_some() {
            self.flash = Some(ts("Device transfer already in progress").to_owned());
            self.dirty_status = true;
            return;
        }
        let cancel = CancelToken::default();
        self.mtp.transfer = Some(MtpTransfer {
            done: 0,
            total: sources.len().max(1),
            current: String::new(),
            cancel: cancel.clone(),
        });
        let ptx = self.mtp.prog_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let res = wpd_ops::upload_to_device(
                &sources,
                &dev_id,
                &dst_segs,
                |p| {
                    let _ = ptx.send(MtpProgMsg::Progress(p));
                    post_msg(hwnd, WM_MTP_PROGRESS);
                },
                &cancel,
            );
            let msg = match res {
                Ok(copied) => MtpProgMsg::Done {
                    copied,
                    dst_dir,
                    err: None,
                },
                Err(e) => MtpProgMsg::Done {
                    copied: 0,
                    dst_dir,
                    err: Some(e.to_string()),
                },
            };
            let _ = ptx.send(msg);
            post_msg(hwnd, WM_MTP_PROGRESS);
        });
    }

    pub(in crate::app) fn mtp_paste(&mut self) -> bool {
        if self.is_mtp_view() {
            let Some((sources, _cut)) = clipboard::get_files(self.hwnd) else {
                return true;
            };
            self.mtp_upload_from_pc(sources, self.model.path.clone());
            return true;
        }
        if !self.is_home() && !self.is_recycle() && !self.is_zip_view() {
            if let Some((dev_id, items)) = self.mtp.clipboard.clone() {
                self.mtp_download_to_pc(dev_id, items, self.model.path.clone());
                return true;
            }
        }
        false
    }

    pub(in crate::app) fn mtp_drop_upload(
        &mut self,
        dest: String,
        sources: Vec<String>,
    ) -> windows::core::Result<()> {
        self.mtp_upload_from_pc(sources, dest);
        self.request_frame_ok()
    }

    pub(in crate::app) fn mtp_create_folder(&mut self) {
        let Some((dev_id, segs)) = wpd_path::parse_mtp_path(&self.model.path) else {
            return;
        };
        let existing: Vec<&str> = self.model.entries.iter().map(|e| e.name.as_str()).collect();
        let mut name = "New folder".to_owned();
        let mut n = 2usize;
        while existing.iter().any(|x| x.eq_ignore_ascii_case(&name)) {
            name = format!("New folder ({n})");
            n += 1;
        }
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        let created_name = name.clone();
        self.edit.rename_when_listed = Some(created_name.clone());
        std::thread::spawn(move || {
            let res = wpd_ops::create_folder_on_device(&dev_id, &segs, &name);
            let msg = crate::app::actions::OpResult::Normal {
                label: None,
                result: res.map(|()| (OpOutcome::Done, Vec::new())),
                stamps: Vec::new(),
                select: Some(created_name),
                start_rename: None,
            };
            let _ = tx.send(msg);
            post_msg(hwnd, WM_OPDONE);
        });
    }

    pub(in crate::app) fn mtp_rename_bg(&mut self, full: String, new_name: String) {
        let Some((dev_id, segs)) = wpd_path::parse_mtp_path(&full) else {
            return;
        };
        self.edit.after_rename = Some(new_name.clone());
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let res = wpd_ops::rename_on_device(&dev_id, &segs, &new_name);
            let msg = crate::app::actions::OpResult::Normal {
                label: None,
                result: res.map(|()| (OpOutcome::Done, Vec::new())),
                stamps: Vec::new(),
                select: Some(new_name),
                start_rename: None,
            };
            let _ = tx.send(msg);
            post_msg(hwnd, WM_OPDONE);
        });
    }

    pub(in crate::app) fn exec_delete_mtp(&mut self, dev_id: String, items: Vec<Vec<String>>) {
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        let cancel = CancelToken::default();
        std::thread::spawn(move || {
            let res = wpd_ops::delete_on_device(&dev_id, &items, &cancel);
            let msg = crate::app::actions::OpResult::Normal {
                label: None,
                result: res.map(|()| (OpOutcome::Done, Vec::new())),
                stamps: Vec::new(),
                select: None,
                start_rename: None,
            };
            let _ = tx.send(msg);
            post_msg(hwnd, WM_OPDONE);
        });
    }
}
