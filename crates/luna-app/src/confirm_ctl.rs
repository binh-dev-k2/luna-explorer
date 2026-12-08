//! Theme-synced in-app modal confirmation dialog for permanent deletes and Empty Recycle Bin.

use std::path::Path;

use super::*;
use crate::i18n::{confirm_delete_permanent, confirm_recycle};
use luna_core::recycle::RecycleItem;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB,
};

#[path = "confirm_paint.rs"]
mod paint;
use paint::{draw_dialog, hit_btn, in_rect, layout, ConfirmLayout};

#[derive(Clone, Debug)]
pub(super) enum ConfirmAction {
    RecycleFiles(Vec<String>),
    DeleteFiles(Vec<String>),
    DeleteRecycle(Vec<RecycleItem>),
    EmptyRecycleBin,
    DeleteMtp {
        dev_id: String,
        items: Vec<Vec<String>>,
    },
    ForceDisconnectDrive {
        root: String,
        forget: bool,
    },
    RepairHelpers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ConfirmBtn {
    Confirm,
    Cancel,
}

#[derive(Clone, Debug)]
pub(super) enum ConfirmMsg {
    Raw(String),
    Key(&'static str),
}

pub(super) struct ConfirmDialog {
    pub title: &'static str,
    pub message: ConfirmMsg,
    pub hint: &'static str,
    pub confirm_label: &'static str,
    pub action: ConfirmAction,
    pub focus: ConfirmBtn,
    pub hot: Option<ConfirmBtn>,
}

impl App {
    pub(super) fn confirm_open(&self) -> bool {
        self.view2.confirm.is_some()
    }

    fn render_confirm(&mut self) -> Result<()> {
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    fn open_confirm(
        &mut self,
        title: &'static str,
        message: ConfirmMsg,
        hint: &'static str,
        confirm_label: &'static str,
        action: ConfirmAction,
        focus: ConfirmBtn,
    ) {
        let _ = self.dismiss_menu();
        self.view2.confirm = Some(ConfirmDialog {
            title,
            message,
            hint,
            confirm_label,
            action,
            focus,
            hot: None,
        });
        let _ = self.render_confirm();
    }

    pub(super) fn open_confirm_files(&mut self, paths: Vec<String>, permanent: bool) {
        if paths.is_empty() {
            return;
        }
        let names = path_names(&paths);
        if permanent {
            self.open_confirm(
                "Delete permanently",
                ConfirmMsg::Raw(confirm_delete_permanent(&names)),
                "This action cannot be undone.",
                "Delete",
                ConfirmAction::DeleteFiles(paths),
                ConfirmBtn::Cancel,
            );
        } else {
            self.open_confirm(
                "Move to Recycle Bin",
                ConfirmMsg::Raw(confirm_recycle(&names)),
                "You can restore items from the Recycle Bin.",
                "Move",
                ConfirmAction::RecycleFiles(paths),
                ConfirmBtn::Cancel,
            );
        }
    }

    pub(super) fn open_confirm_delete_recycle(&mut self, items: Vec<RecycleItem>) {
        if items.is_empty() {
            return;
        }
        let names: Vec<String> = items.iter().map(|it| it.name.clone()).collect();
        self.open_confirm(
            "Delete permanently",
            ConfirmMsg::Raw(confirm_delete_permanent(&names)),
            "This action cannot be undone.",
            "Delete",
            ConfirmAction::DeleteRecycle(items),
            ConfirmBtn::Cancel,
        );
    }

    pub(super) fn open_confirm_empty_recycle(&mut self) {
        self.open_confirm(
            "Empty Recycle Bin",
            ConfirmMsg::Key("Permanently delete all items in the Recycle Bin?"),
            "This action cannot be undone.",
            "Empty",
            ConfirmAction::EmptyRecycleBin,
            ConfirmBtn::Cancel,
        );
    }

    pub(super) fn open_confirm_repair(&mut self, missing: &[&str]) {
        self.open_confirm(
            "Missing helper files",
            ConfirmMsg::Raw(crate::i18n::missing_helpers_msg(&missing.join(", "))),
            "Download the matching release package to add them?",
            "Download",
            ConfirmAction::RepairHelpers,
            ConfirmBtn::Confirm,
        );
    }

    pub(super) fn open_confirm_delete_mtp(
        &mut self,
        dev_id: String,
        items: Vec<Vec<String>>,
        names: Vec<String>,
    ) {
        self.open_confirm(
            "Delete permanently from device",
            ConfirmMsg::Raw(confirm_delete_permanent(&names)),
            "This action cannot be undone.",
            "Delete",
            ConfirmAction::DeleteMtp { dev_id, items },
            ConfirmBtn::Cancel,
        );
    }

    fn close_confirm(&mut self) -> Result<()> {
        self.view2.confirm = None;
        self.render_confirm()
    }

    fn exec_confirm(&mut self) -> Result<()> {
        let Some(dlg) = self.view2.confirm.take() else {
            return Ok(());
        };
        self.render_confirm()?;
        match dlg.action {
            ConfirmAction::RecycleFiles(paths) => self.exec_recycle_files(paths),
            ConfirmAction::DeleteFiles(paths) => self.exec_delete_files(paths),
            ConfirmAction::DeleteRecycle(items) => self.exec_delete_recycle(items),
            ConfirmAction::EmptyRecycleBin => self.exec_empty_recycle(),
            ConfirmAction::DeleteMtp { dev_id, items } => self.exec_delete_mtp(dev_id, items),
            ConfirmAction::ForceDisconnectDrive { root, forget } => {
                self.net_disconnect_cmd(root, true, forget)
            }
            ConfirmAction::RepairHelpers => self.repair_helpers_clicked(),
        }
        Ok(())
    }

    pub(super) fn paint_confirm(&mut self) -> Result<bool> {
        let Some(dlg) = self.view2.confirm.as_ref() else {
            return Ok(false);
        };
        self.scene.paint_overlay(
            &self.gpu,
            &self.fonts,
            Some(&|p, w, h| {
                let l = layout(w, h, p.scale);
                draw_dialog(p, dlg, &l, w, h, p.scale);
            }),
        )?;
        Ok(true)
    }

    fn confirm_layout(&self) -> ConfirmLayout {
        let (w, h, s) = self.overlay_size();
        layout(w, h, s)
    }

    pub(super) fn confirm_hover(&mut self, x: f32, y: f32) -> Result<()> {
        let hot = hit_btn(&self.confirm_layout(), x, y);
        let Some(dlg) = self.view2.confirm.as_mut() else {
            return Ok(());
        };
        if dlg.hot != hot {
            dlg.hot = hot;
            self.render_confirm()?;
        }
        Ok(())
    }

    pub(super) fn confirm_click(&mut self, x: f32, y: f32) -> Result<()> {
        if self.view2.confirm.is_none() {
            return Ok(());
        }
        let l = self.confirm_layout();
        match hit_btn(&l, x, y) {
            Some(ConfirmBtn::Confirm) => self.exec_confirm(),
            Some(ConfirmBtn::Cancel) => self.close_confirm(),
            None if !in_rect(l.card, x, y) => self.close_confirm(),
            None => Ok(()),
        }
    }

    pub(super) fn confirm_key(&mut self, vk: VIRTUAL_KEY) -> Option<Result<bool>> {
        let focus = self.view2.confirm.as_ref()?.focus;
        match vk {
            VK_ESCAPE => Some(self.close_confirm().map(|()| true)),
            VK_TAB | VK_LEFT | VK_RIGHT => {
                if let Some(dlg) = self.view2.confirm.as_mut() {
                    dlg.focus = match dlg.focus {
                        ConfirmBtn::Cancel => ConfirmBtn::Confirm,
                        ConfirmBtn::Confirm => ConfirmBtn::Cancel,
                    };
                }
                Some(self.render_confirm().map(|()| true))
            }
            VK_RETURN | VK_SPACE => match focus {
                ConfirmBtn::Confirm => Some(self.exec_confirm().map(|()| true)),
                ConfirmBtn::Cancel => Some(self.close_confirm().map(|()| true)),
            },
            _ => Some(Ok(true)),
        }
    }
}

#[cfg(test)]
#[path = "confirm_tests.rs"]
mod tests;

fn path_names(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .map(|p| {
            Path::new(p)
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_string)
                .unwrap_or_else(|| p.clone())
        })
        .collect()
}
