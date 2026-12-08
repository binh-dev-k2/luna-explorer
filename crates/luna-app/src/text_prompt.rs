//! Lightweight modal text-input dialog (rename network drive, add/rename sidebar page).

use super::*;
use crate::i18n::ts;
use crate::textfield::{Key, TextField};
use luna_render::{px_rect, rgba, RectF};
use luna_ui::palette::on_accent;
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_BACK, VK_DELETE, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT,
};

#[derive(Clone, Debug)]
pub(in crate::app) enum ArchiveRetry {
    Extract {
        path: String,
        dir: String,
    },
    SmartExtract {
        archives: Vec<String>,
        cfg: luna_core::smart_extract::SmartExtractConfig,
    },
}

#[derive(Clone, Debug)]
pub(super) enum PromptKind {
    RenameNetDrive(String),
    AddSidebarPage,
    RenameSidebarPage(usize),
    ArchivePassword(ArchiveRetry),
}

pub(super) struct TextPrompt {
    pub title: &'static str,
    pub field: TextField,
    pub kind: PromptKind,
    pub hot: Option<bool>, // true=OK, false=Cancel
    pub masked: bool,
    pub button_label: &'static str,
}

pub fn layout_rects(w: f32, h: f32, s: f32) -> (RectF, RectF, RectF, RectF) {
    let cw = (w - 40.0 * s).min(420.0 * s);
    let ch = 152.0 * s;
    let x0 = (w - cw) / 2.0;
    let y0 = (h - ch) / 2.0;
    let card = px_rect(x0, y0, x0 + cw, y0 + ch);
    let input = px_rect(
        x0 + 20.0 * s,
        y0 + 52.0 * s,
        x0 + cw - 20.0 * s,
        y0 + 84.0 * s,
    );
    let cancel = px_rect(
        x0 + cw - 196.0 * s,
        y0 + ch - 46.0 * s,
        x0 + cw - 112.0 * s,
        y0 + ch - 16.0 * s,
    );
    let ok = px_rect(
        x0 + cw - 104.0 * s,
        y0 + ch - 46.0 * s,
        x0 + cw - 20.0 * s,
        y0 + ch - 16.0 * s,
    );
    (card, input, ok, cancel)
}

impl App {
    pub(super) fn prompt_open(&self) -> bool {
        self.view2.prompt.is_some()
    }

    pub(super) fn open_text_prompt(
        &mut self,
        title: &'static str,
        initial: &str,
        kind: PromptKind,
    ) {
        let _ = self.dismiss_menu();
        let field = TextField::new(initial);
        self.view2.prompt = Some(TextPrompt {
            title,
            field,
            kind,
            hot: None,
            masked: false,
            button_label: "Save",
        });
        self.dirty_chrome = true;
        self.request_frame();
    }

    pub(super) fn open_archive_password_prompt(&mut self, retry: ArchiveRetry) {
        let _ = self.dismiss_menu();
        self.view2.prompt = Some(TextPrompt {
            title: "Enter archive password",
            field: TextField::new(""),
            kind: PromptKind::ArchivePassword(retry),
            hot: None,
            masked: true,
            button_label: "Extract",
        });
        self.dirty_chrome = true;
        self.request_frame();
    }

    pub(super) fn prompt_key(&mut self, vk: VIRTUAL_KEY) -> Option<Result<bool>> {
        self.view2.prompt.as_ref()?;
        if vk == VK_ESCAPE {
            self.view2.prompt = None;
            self.dirty_chrome = true;
            return Some(self.request_frame_ok().map(|()| true));
        }
        if vk == VK_RETURN {
            self.submit_text_prompt();
            return Some(Ok(true));
        }
        let key = match vk {
            VK_LEFT => Key::Left,
            VK_RIGHT => Key::Right,
            VK_HOME => Key::Home,
            VK_END => Key::End,
            VK_BACK => Key::Back,
            VK_DELETE => Key::Delete,
            _ => return Some(Ok(true)),
        };
        if let Some(pr) = self.view2.prompt.as_mut() {
            pr.field.key(key, false, false, || None, |_| {});
        }
        self.dirty_chrome = true;
        Some(self.request_frame_ok().map(|()| true))
    }

    pub(super) fn prompt_char(&mut self, ch: char) -> bool {
        let Some(pr) = self.view2.prompt.as_mut() else {
            return false;
        };
        if !ch.is_control() {
            pr.field.insert(ch.encode_utf8(&mut [0; 4]));
            self.dirty_chrome = true;
            self.request_frame();
        }
        true
    }

    pub(super) fn prompt_click(&mut self, x: f32, y: f32) -> bool {
        if self.view2.prompt.is_none() {
            return false;
        }
        let (w, h, s) = self.overlay_size();
        let (_, _, ok, cancel) = layout_rects(w, h, s);
        if in_rect(x, y, &ok) {
            self.submit_text_prompt();
        } else if in_rect(x, y, &cancel) {
            self.view2.prompt = None;
            self.dirty_chrome = true;
            self.request_frame();
        }
        true
    }

    pub(super) fn prompt_hover(&mut self, x: f32, y: f32) -> bool {
        if self.view2.prompt.is_none() {
            return false;
        }
        let (w, h, s) = self.overlay_size();
        let (_, _, ok, cancel) = layout_rects(w, h, s);
        let hot = if in_rect(x, y, &ok) {
            Some(true)
        } else if in_rect(x, y, &cancel) {
            Some(false)
        } else {
            None
        };
        if let Some(pr) = self.view2.prompt.as_mut() {
            if pr.hot != hot {
                pr.hot = hot;
                self.dirty_chrome = true;
                self.request_frame();
            }
        }
        true
    }

    fn submit_text_prompt(&mut self) {
        let Some(pr) = self.view2.prompt.take() else {
            return;
        };
        let text = pr.field.text().to_owned();
        match pr.kind {
            PromptKind::RenameNetDrive(root) => self.net_rename_apply(&root, &text),
            PromptKind::AddSidebarPage => self.add_sidebar_page_apply(&text),
            PromptKind::RenameSidebarPage(idx) => self.rename_sidebar_page_apply(idx, &text),
            PromptKind::ArchivePassword(retry) => match retry {
                ArchiveRetry::Extract { path, dir } => {
                    self.launch_extract_archive(path, dir, Some(text));
                }
                ArchiveRetry::SmartExtract { archives, cfg } => {
                    self.run_smart_extract_with_password(archives, cfg, Some(text));
                }
            },
        }
        self.dirty_chrome = true;
        self.request_frame();
    }

    pub(super) fn paint_text_prompt(&mut self) -> Result<bool> {
        let Some(pr) = self.view2.prompt.as_ref() else {
            return Ok(false);
        };
        let btn_ok = ts(pr.button_label);
        let masked_field = pr.masked.then(|| {
            let dots = "\u{2022}".repeat(pr.field.text().chars().count());
            TextField::new(&dots)
        });
        let display_field = masked_field.as_ref().unwrap_or(&pr.field);
        let (w, _h, s) = self.overlay_size();
        let view = display_field.view((w.min(420.0 * s) - 56.0 * s).max(40.0), |t| {
            luna_ui::measure(&self.gpu.dwrite, &self.fonts.body, t).unwrap_or(0.0)
        });
        let paint = |p: &mut Painter, width: f32, height: f32| {
            let (ps, pal, fonts) = (p.scale, palette(), p.fonts);
            p.fill(px_rect(0.0, 0.0, width, height), rgba(0, 0, 0, 0.42));
            let (card, input, ok, cancel) = layout_rects(width, height, ps);
            p.draw_shadow(card, 10.0 * ps);
            p.fill_round(card, 10.0 * ps, pal.surface);
            p.stroke_round(card, 10.0 * ps, pal.stroke, 1.0 * ps);
            p.text(
                ts(pr.title),
                &fonts.title,
                px_rect(
                    card.left + 20.0 * ps,
                    card.top + 14.0 * ps,
                    card.right - 20.0 * ps,
                    card.top + 44.0 * ps,
                ),
                pal.text,
            );
            p.fill_round(input, 6.0 * ps, pal.card);
            p.stroke_round(input, 6.0 * ps, pal.accent, 1.5 * ps);
            p.text_raw(
                &view.text,
                &fonts.body,
                px_rect(
                    input.left + 8.0 * ps,
                    input.top,
                    input.right - 8.0 * ps,
                    input.bottom,
                ),
                pal.text,
            );
            for (r, is_ok, lbl) in [(ok, true, btn_ok), (cancel, false, ts("Cancel"))] {
                let hovered = pr.hot == Some(is_ok);
                let bg = if is_ok {
                    if hovered {
                        pal.hover
                    } else {
                        pal.accent
                    }
                } else if hovered {
                    pal.hover
                } else {
                    pal.card
                };
                p.fill_round(r, 6.0 * ps, bg);
                p.text(
                    lbl,
                    &fonts.header_center,
                    r,
                    if is_ok && !hovered {
                        on_accent(pal.accent)
                    } else {
                        pal.text
                    },
                );
            }
        };
        self.scene
            .paint_overlay(&self.gpu, &self.fonts, Some(&paint))?;
        Ok(true)
    }
}

fn in_rect(x: f32, y: f32, r: &RectF) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
