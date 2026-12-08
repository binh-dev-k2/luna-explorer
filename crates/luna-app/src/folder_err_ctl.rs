//! Background probing and click handling for folder access errors, Git banner, and Drive Info actions.

use std::ffi::c_void;

use super::{paint, FolderErrAction, WM_FOLDER_REASON};
use crate::app::{path, App};
use luna_core::folder_error::probe_and_classify;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL};

impl App {
    pub(in crate::app) fn probe_folder_error_if_failed(&mut self) {
        let Some(err) = self.model.last_error.clone() else {
            self.view2.folder_reason = None;
            return;
        };
        let path = self.model.path.clone();
        let tx = self.view2.reason_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let reason = probe_and_classify(&path, &err);
            let _ = tx.send((path, reason));
            // SAFETY: Wakes UI thread when folder access classification completes.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_FOLDER_REASON,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }

    pub(in crate::app) fn on_folder_reason(&mut self) -> Result<()> {
        while let Ok((p, reason)) = self.view2.reason_rx.try_recv() {
            if p.eq_ignore_ascii_case(&self.model.path) {
                self.view2.folder_reason = Some((p, reason));
            }
        }
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    pub(in crate::app) fn paint_active_notice(&mut self) -> Result<()> {
        let s = self.scene.scale;
        if let Some((ref p, ref reason)) = self.view2.folder_reason {
            if p.eq_ignore_ascii_case(&self.model.path) && !self.is_home() {
                let reason = reason.clone();
                let mut hits = std::mem::take(&mut self.view2.folder_err_hits);
                let hot = self.view2.folder_err_hot.clone();
                let y = self.scene.list_top() as f32 + 24.0 * s;
                let res = self.scene.paint_notice_panel(
                    &self.gpu,
                    &self.fonts,
                    y,
                    (230.0 * s).round() as u32,
                    &mut |painter, w, h| {
                        paint(painter, w, h, &reason, hot.as_ref(), &mut hits);
                    },
                );
                self.view2.folder_err_hits = hits;
                return res;
            }
        }
        if let Some(repo) = self.view2.git.prompt_repo.clone() {
            if !self.is_home() && !self.is_recycle() {
                let hot = self.view2.git.prompt_hot;
                let y = self.scene.list_top() as f32;
                return self.scene.paint_notice_panel(
                    &self.gpu,
                    &self.fonts,
                    y,
                    (36.0 * s).round() as u32,
                    &mut |painter, w, _| {
                        crate::app::git_ctl::paint_prompt(painter, &repo, 0.0, 0.0, w, hot);
                    },
                );
            }
        }
        self.scene
            .set_notice(&self.gpu, &self.fonts, self.notice().as_deref())
    }

    pub(in crate::app) fn folder_err_or_git_click(&mut self, x: f32, y: f32) -> Result<bool> {
        let s = self.scene.scale;
        let lx = x - self.scene.list_x() as f32;
        if lx < 0.0 || lx >= self.scene.list_w() as f32 {
            return Ok(false);
        }
        if self.view2.folder_reason.is_some() {
            let ny = y - (self.scene.list_top() as f32 + 24.0 * s);
            if let Some(act) = self
                .view2
                .folder_err_hits
                .iter()
                .find(|(r, _)| lx >= r.left && lx < r.right && ny >= r.top && ny < r.bottom)
                .map(|(_, a)| a.clone())
            {
                match act {
                    FolderErrAction::OpenTarget(t) => self.navigate(t, true),
                    FolderErrAction::GoUp => {
                        if let Some(up) = crate::app::chrome::up_target_of(&self.model.path) {
                            self.navigate(up, true);
                        }
                    }
                    FolderErrAction::UnlockBitLocker(drv) => {
                        self.unlock_bitlocker_cmd(drv, Some(self.model.path.clone()));
                    }
                    FolderErrAction::NetworkSignIn(p) => self.net_signin_cmd(p),
                    FolderErrAction::OpenAsAdmin => {
                        if let Ok(exe) = std::env::current_exe() {
                            let exe_w = path::to_wide_z(&exe.to_string_lossy());
                            let arg_w = path::to_wide_z(&format!("\"{}\"", self.model.path));
                            // SAFETY: Launches elevated Luna instance on user click ("Open as administrator").
                            unsafe {
                                ShellExecuteW(
                                    Some(self.hwnd),
                                    w!("runas"),
                                    PCWSTR(exe_w.as_ptr()),
                                    PCWSTR(arg_w.as_ptr()),
                                    None,
                                    SW_SHOWNORMAL,
                                );
                            }
                        }
                    }
                }
                self.request_frame();
                return Ok(true);
            }
        }
        if self.view2.git.prompt_repo.is_some() && !self.is_home() && !self.is_recycle() {
            let ny = y - self.scene.list_top() as f32;
            if ny >= 0.0 && ny < 36.0 * s {
                let (_, allow, deny) =
                    crate::app::git_ctl::prompt_layout(0.0, 0.0, self.scene.list_w() as f32, s);
                if lx >= allow.0 && lx < allow.2 && ny >= allow.1 && ny < allow.3 {
                    self.decide_git_trust(true)?;
                    return Ok(true);
                }
                if lx >= deny.0 && lx < deny.2 && ny >= deny.1 && ny < deny.3 {
                    self.decide_git_trust(false)?;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub(in crate::app) fn preview_drive_click(&mut self, x: f32, y: f32) -> bool {
        if self.view2.drive.info.is_none() || self.scene.preview_w == 0 {
            return false;
        }
        let px = x - (self.scene.width - self.scene.preview_w) as f32;
        let py = y - self.scene.content_top() as f32;
        let Some(act) = self
            .view2
            .drive_hits
            .iter()
            .find(|(r, _)| px >= r.left && px < r.right && py >= r.top && py < r.bottom)
            .map(|(_, a)| a.clone())
        else {
            return false;
        };
        use crate::app::preview_drive_view::DriveAction;
        match act {
            DriveAction::Unlock(r) => self.unlock_bitlocker_cmd(r, None),
            DriveAction::Eject(r, k) => self.eject_drive_cmd(r, k),
            DriveAction::AutoPlay(r) => self.autoplay_drive_cmd(r),
            DriveAction::Format(r) => self.format_drive_cmd(r),
            DriveAction::Disconnect(r) => self.net_disconnect_cmd(r, false, false),
        }
        true
    }
}
