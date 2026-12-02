//! Theme-synced in-app modal confirmation dialog for permanent deletes and Empty Recycle Bin.

use std::path::Path;

use super::*;
use crate::i18n::confirm_delete_permanent;
use luna_core::recycle::RecycleItem;
use luna_render::{px_rect, rgba, Color};
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB,
};

const CARD_W: f32 = 440.0;
const CARD_H: f32 = 186.0;
const BTN_W: f32 = 112.0;
const BTN_H: f32 = 32.0;
const PAD: f32 = 22.0;

#[derive(Clone, Debug)]
pub(super) enum ConfirmAction {
    DeleteFiles(Vec<String>),
    DeleteRecycle(Vec<RecycleItem>),
    EmptyRecycleBin,
    Elevate(luna_core::elevate::AdminJob),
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

#[derive(Clone, Copy, Debug)]
struct ConfirmLayout {
    card: D2D_RECT_F,
    icon: D2D_RECT_F,
    title: D2D_RECT_F,
    msg: D2D_RECT_F,
    hint: D2D_RECT_F,
    confirm_btn: D2D_RECT_F,
    cancel_btn: D2D_RECT_F,
}

fn layout(w: f32, h: f32, s: f32) -> ConfirmLayout {
    let pad = PAD * s;
    let cw = (CARD_W * s).min((w - 32.0 * s).max(280.0 * s));
    let ch = CARD_H * s;
    let left = ((w - cw) * 0.5).max(0.0);
    let top = ((h - ch) * 0.5).max(0.0);
    let right = left + cw;
    let bottom = top + ch;

    let icon_sz = 28.0 * s;
    let icon = px_rect(
        left + pad,
        top + pad,
        left + pad + icon_sz,
        top + pad + icon_sz,
    );
    let title = px_rect(
        icon.right + 10.0 * s,
        top + pad,
        right - pad,
        top + pad + icon_sz,
    );
    let msg = px_rect(
        left + pad,
        top + pad + 40.0 * s,
        right - pad,
        top + pad + 66.0 * s,
    );
    let hint = px_rect(
        left + pad,
        top + pad + 68.0 * s,
        right - pad,
        top + pad + 90.0 * s,
    );

    let bw = BTN_W * s;
    let bh = BTN_H * s;
    let gap = 10.0 * s;
    let btn_b = bottom - pad;
    let btn_t = btn_b - bh;
    let cancel_btn = px_rect(right - pad - bw, btn_t, right - pad, btn_b);
    let confirm_btn = px_rect(
        cancel_btn.left - gap - bw,
        btn_t,
        cancel_btn.left - gap,
        btn_b,
    );

    ConfirmLayout {
        card: px_rect(left, top, right, bottom),
        icon,
        title,
        msg,
        hint,
        confirm_btn,
        cancel_btn,
    }
}

fn in_rect(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn hit_btn(l: &ConfirmLayout, x: f32, y: f32) -> Option<ConfirmBtn> {
    if in_rect(l.confirm_btn, x, y) {
        Some(ConfirmBtn::Confirm)
    } else if in_rect(l.cancel_btn, x, y) {
        Some(ConfirmBtn::Cancel)
    } else {
        None
    }
}

fn draw_dialog(p: &mut Painter, dlg: &ConfirmDialog, l: &ConfirmLayout, w: f32, h: f32, s: f32) {
    let pal = palette();
    p.fill(px_rect(0.0, 0.0, w, h), rgba(0, 0, 0, 0.45));
    p.fill_round(l.card, 12.0 * s, pal.overlay_bg);
    p.stroke_round(l.card, 12.0 * s, pal.divider, 1.0 * s);

    let is_elevate = matches!(dlg.action, ConfirmAction::Elevate(_));
    let tint = if is_elevate { pal.accent } else { pal.danger };
    let icon_bg = Color { a: 0.16, ..tint };
    p.fill_round(l.icon, 6.0 * s, icon_bg);
    let glyph = if is_elevate { "\u{EA18}" } else { "\u{E7BA}" };
    p.text_raw(glyph, &p.fonts.icons, l.icon, tint);
    p.text(dlg.title, &p.fonts.title, l.title, pal.text);
    match &dlg.message {
        ConfirmMsg::Raw(text) => p.text_raw(text, &p.fonts.body, l.msg, pal.text),
        ConfirmMsg::Key(key) => p.text(key, &p.fonts.body, l.msg, pal.text),
    }
    p.text(dlg.hint, &p.fonts.body, l.hint, pal.text_muted);

    let confirm_bg = if is_elevate {
        if dlg.hot == Some(ConfirmBtn::Confirm) {
            Color {
                a: 0.85,
                ..pal.accent
            }
        } else {
            pal.accent
        }
    } else if dlg.hot == Some(ConfirmBtn::Confirm) {
        rgba(216, 56, 41, 1.0)
    } else {
        rgba(196, 43, 28, 1.0)
    };
    p.fill_round(l.confirm_btn, 6.0 * s, confirm_bg);
    if dlg.focus == ConfirmBtn::Confirm {
        p.stroke_round(l.confirm_btn, 6.0 * s, pal.text, 1.5 * s);
    }
    p.text(
        dlg.confirm_label,
        &p.fonts.header_center,
        l.confirm_btn,
        rgba(255, 255, 255, 0.98),
    );

    let cancel_bg = if dlg.hot == Some(ConfirmBtn::Cancel) {
        pal.card_hover
    } else {
        pal.card
    };
    p.fill_round(l.cancel_btn, 6.0 * s, cancel_bg);
    if dlg.focus == ConfirmBtn::Cancel {
        p.stroke_round(l.cancel_btn, 6.0 * s, pal.accent, 1.5 * s);
    } else {
        p.stroke_round(l.cancel_btn, 6.0 * s, pal.divider, 1.0 * s);
    }
    p.text("Cancel", &p.fonts.header_center, l.cancel_btn, pal.text);
}

impl App {
    pub(super) fn confirm_open(&self) -> bool {
        self.view2.confirm.is_some()
    }

    fn render_confirm(&mut self) -> Result<()> {
        self.dirty_chrome = true;
        self.render()
    }

    fn open_confirm(&mut self, dlg: ConfirmDialog) {
        let _ = self.dismiss_menu();
        self.view2.confirm = Some(dlg);
        let _ = self.render_confirm();
    }

    pub(super) fn open_confirm_delete_files(&mut self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let names: Vec<String> = paths
            .iter()
            .map(|p| {
                Path::new(p)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| p.clone())
            })
            .collect();
        self.open_confirm(ConfirmDialog {
            title: "Delete permanently",
            message: ConfirmMsg::Raw(confirm_delete_permanent(&names)),
            hint: "This action cannot be undone.",
            confirm_label: "Delete",
            action: ConfirmAction::DeleteFiles(paths),
            focus: ConfirmBtn::Cancel,
            hot: None,
        });
    }

    pub(super) fn open_confirm_delete_recycle(&mut self, items: Vec<RecycleItem>) {
        if items.is_empty() {
            return;
        }
        let names: Vec<String> = items.iter().map(|it| it.name.clone()).collect();
        self.open_confirm(ConfirmDialog {
            title: "Delete permanently",
            message: ConfirmMsg::Raw(confirm_delete_permanent(&names)),
            hint: "This action cannot be undone.",
            confirm_label: "Delete",
            action: ConfirmAction::DeleteRecycle(items),
            focus: ConfirmBtn::Cancel,
            hot: None,
        });
    }

    pub(super) fn open_confirm_empty_recycle(&mut self) {
        self.open_confirm(ConfirmDialog {
            title: "Empty Recycle Bin",
            message: ConfirmMsg::Key("Permanently delete all items in the Recycle Bin?"),
            hint: "This action cannot be undone.",
            confirm_label: "Empty",
            action: ConfirmAction::EmptyRecycleBin,
            focus: ConfirmBtn::Cancel,
            hot: None,
        });
    }

    pub(super) fn open_confirm_elevate(&mut self, job: luna_core::elevate::AdminJob) {
        self.open_confirm(ConfirmDialog {
            title: "Administrator permission required",
            message: ConfirmMsg::Key("Run this action as administrator?"),
            hint: "Windows UAC will ask for your approval.",
            confirm_label: "Continue",
            action: ConfirmAction::Elevate(job),
            focus: ConfirmBtn::Confirm,
            hot: None,
        });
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
            ConfirmAction::DeleteFiles(paths) => self.exec_delete_files(paths),
            ConfirmAction::DeleteRecycle(items) => self.exec_delete_recycle(items),
            ConfirmAction::EmptyRecycleBin => self.exec_empty_recycle(),
            ConfirmAction::Elevate(job) => self.exec_elevate(job),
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

    pub(super) fn confirm_hover(&mut self, x: f32, y: f32) -> Result<()> {
        let l = layout(
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
        );
        let hot = hit_btn(&l, x, y);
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
        let l = layout(
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
        );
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
mod tests {
    use super::*;

    #[test]
    fn confirm_card_layout_and_hits() {
        let l = layout(1000.0, 700.0, 1.0);
        assert!(in_rect(l.card, 500.0, 350.0));
        assert!(l.confirm_btn.right < l.cancel_btn.left);
        assert_eq!(
            hit_btn(
                &l,
                (l.confirm_btn.left + l.confirm_btn.right) * 0.5,
                (l.confirm_btn.top + l.confirm_btn.bottom) * 0.5
            ),
            Some(ConfirmBtn::Confirm)
        );
        assert_eq!(
            hit_btn(
                &l,
                (l.cancel_btn.left + l.cancel_btn.right) * 0.5,
                (l.cancel_btn.top + l.cancel_btn.bottom) * 0.5
            ),
            Some(ConfirmBtn::Cancel)
        );
        assert_eq!(hit_btn(&l, l.card.left + 10.0, l.card.top + 10.0), None);
    }
}
