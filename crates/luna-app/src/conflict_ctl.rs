//! Controller for Luna's in-app Copy/Move conflict prompt modal (`WM_CONFLICT`).

use std::sync::mpsc::SyncSender;

use super::*;
use luna_core::ops::{ConflictChoice, ConflictInfo};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB,
};

#[path = "conflict_paint.rs"]
mod paint;

fn no_bin_of(m: &Option<ConflictModal>) -> bool {
    m.as_ref().is_some_and(|d| d.info.no_recycle_bin)
}

pub(super) const WM_CONFLICT: u32 = WM_APP + 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ConflictHit {
    Replace,
    Skip,
    KeepBoth,
    Cancel,
    ApplyAll,
}

pub(super) struct ConflictRequest {
    pub info: ConflictInfo,
    pub reply: SyncSender<(ConflictChoice, bool)>,
}

pub(super) struct ConflictModal {
    pub info: ConflictInfo,
    pub apply_all: bool,
    pub focus: ConflictHit,
    pub hot: Option<ConflictHit>,
    pub reply: Option<SyncSender<(ConflictChoice, bool)>>,
}

impl App {
    pub(super) fn conflict_open(&self) -> bool {
        self.view2.conflict.is_some()
    }

    pub(super) fn on_conflict_request(&mut self) -> Result<()> {
        if self.view2.conflict.is_some() {
            return Ok(());
        }
        if let Ok(req) = self.view2.conflict_rx.try_recv() {
            let _ = self.dismiss_menu();
            let no_bin = req.info.no_recycle_bin;
            self.view2.conflict = Some(ConflictModal {
                info: req.info,
                apply_all: false,
                focus: if no_bin {
                    ConflictHit::Cancel
                } else {
                    ConflictHit::KeepBoth
                },
                hot: None,
                reply: Some(req.reply),
            });
            self.dirty_chrome = true;
            self.request_frame();
        }
        Ok(())
    }

    pub(super) fn paint_conflict(&mut self) -> Result<bool> {
        let Some(dlg) = self.view2.conflict.take() else {
            return Ok(false);
        };
        let draw = |p: &mut luna_ui::Painter, w: f32, h: f32| paint::draw(p, &dlg, w, h);
        let res = self
            .scene
            .paint_overlay(&self.gpu, &self.fonts, Some(&draw));
        self.view2.conflict = Some(dlg);
        res.map(|()| true)
    }

    pub(super) fn conflict_hover(&mut self, x: f32, y: f32) -> Result<()> {
        let (w, h, s) = (
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
        );
        let next = paint::hit(
            &paint::layout(w, h, s, no_bin_of(&self.view2.conflict)),
            x,
            y,
        );
        if let Some(d) = self.view2.conflict.as_mut() {
            if d.hot != next {
                d.hot = next;
                self.dirty_chrome = true;
                return self.request_frame_ok();
            }
        }
        Ok(())
    }

    pub(super) fn conflict_click(&mut self, x: f32, y: f32) -> Result<()> {
        let (w, h, s) = (
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
        );
        let clicked = paint::hit(
            &paint::layout(w, h, s, no_bin_of(&self.view2.conflict)),
            x,
            y,
        );
        match clicked {
            Some(ConflictHit::ApplyAll) => {
                if let Some(d) = self.view2.conflict.as_mut() {
                    d.apply_all = !d.apply_all;
                    d.focus = ConflictHit::ApplyAll;
                }
                self.dirty_chrome = true;
                self.request_frame_ok()
            }
            Some(h_btn) => self.resolve_conflict_hit(h_btn),
            None => Ok(()),
        }
    }

    pub(super) fn conflict_key(&mut self, vk: VIRTUAL_KEY) -> Option<Result<bool>> {
        let d = self.view2.conflict.as_mut()?;
        let no_bin = d.info.no_recycle_bin;
        let order: &[ConflictHit] = if no_bin {
            &[ConflictHit::Replace, ConflictHit::Skip, ConflictHit::Cancel]
        } else {
            &[
                ConflictHit::Replace,
                ConflictHit::Skip,
                ConflictHit::KeepBoth,
                ConflictHit::Cancel,
            ]
        };
        match vk {
            VK_ESCAPE => {
                return Some(
                    self.resolve_conflict_hit(ConflictHit::Cancel)
                        .map(|()| true),
                )
            }
            VK_TAB | VK_RIGHT | VK_LEFT => {
                let cur = order.iter().position(|&c| c == d.focus).unwrap_or(2);
                let step = if vk == VK_LEFT { order.len() - 1 } else { 1 };
                d.focus = order[(cur + step) % order.len()];
                self.dirty_chrome = true;
                return Some(self.request_frame_ok().map(|()| true));
            }
            VK_SPACE if d.focus == ConflictHit::ApplyAll => {
                d.apply_all = !d.apply_all;
                self.dirty_chrome = true;
                return Some(self.request_frame_ok().map(|()| true));
            }
            VK_RETURN | VK_SPACE => {
                let f = d.focus;
                if f == ConflictHit::ApplyAll {
                    d.apply_all = !d.apply_all;
                    self.dirty_chrome = true;
                    return Some(self.request_frame_ok().map(|()| true));
                }
                return Some(self.resolve_conflict_hit(f).map(|()| true));
            }
            _ => {}
        }
        Some(Ok(true))
    }

    fn resolve_conflict_hit(&mut self, hit: ConflictHit) -> Result<()> {
        let Some(mut dlg) = self.view2.conflict.take() else {
            return Ok(());
        };
        let choice = match hit {
            ConflictHit::Replace if dlg.info.no_recycle_bin => ConflictChoice::ReplacePermanent,
            ConflictHit::Replace => ConflictChoice::Replace,
            ConflictHit::Skip => ConflictChoice::Skip,
            ConflictHit::KeepBoth => ConflictChoice::KeepBoth,
            ConflictHit::Cancel | ConflictHit::ApplyAll => ConflictChoice::Cancel,
        };
        if let Some(reply) = dlg.reply.take() {
            let _ = reply.send((choice, dlg.apply_all));
        }
        self.dirty_chrome = true;
        self.request_frame();
        self.on_conflict_request()
    }
}
