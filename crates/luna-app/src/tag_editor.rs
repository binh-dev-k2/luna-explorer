//! Controller for creating, renaming, recoloring, and deleting custom color tags.

use super::tag_ui::{
    editor_hit, editor_size, paint_editor, EditorHit, EditorMode, TagEditor, ED_INNER_W_DIP,
    ED_PAD_DIP,
};
use super::*;
use crate::textfield::TextField;
use luna_core::clipboard;
use luna_core::tags::{PALETTE, TAG_PREFIX};
use luna_ui::measure;

impl App {
    pub(super) fn open_tag_creator(
        &mut self,
        x: f32,
        y: f32,
        assign_paths: Vec<String>,
    ) -> Result<()> {
        let defs = self.view2.tags.store.defs();
        let rgb = PALETTE
            .iter()
            .copied()
            .find(|c| !defs.iter().any(|d| d.rgb == *c))
            .unwrap_or(PALETTE[defs.len() % PALETTE.len()]);
        self.show_editor(x, y, EditorMode::Create { assign_paths }, "", rgb)
    }

    pub(super) fn open_tag_editor(&mut self, x: f32, y: f32, id: &str) -> Result<()> {
        let Some(def) = self.view2.tags.store.def(id).cloned() else {
            return Ok(());
        };
        let shown = crate::i18n::tr_owned(&def.name);
        self.show_editor(x, y, EditorMode::Edit { id: def.id }, &shown, def.rgb)
    }

    fn show_editor(
        &mut self,
        x: f32,
        y: f32,
        mode: EditorMode,
        initial: &str,
        rgb: (u8, u8, u8),
    ) -> Result<()> {
        let _ = self.dismiss_menu();
        self.end_edit()?;
        self.view2.tags.popup = None;
        let s = self.scene.scale;
        let (w, h) = editor_size(s);
        let px = x.clamp(
            8.0 * s,
            (self.scene.width as f32 - w - 8.0 * s).max(8.0 * s),
        );
        let py = y.clamp(
            8.0 * s,
            (self.scene.height as f32 - h - 8.0 * s).max(8.0 * s),
        );
        self.view2.tags.editor = Some(TagEditor {
            x: px,
            y: py,
            mode,
            field: TextField::new(initial),
            rgb,
            hover: None,
        });
        self.paint_tag_popup()?;
        self.request_frame_ok()
    }

    pub(super) fn paint_tag_editor(&self, ed: &TagEditor) -> Result<()> {
        let s = self.scene.scale;
        let (w, h) = editor_size(s);
        let avail = (ED_INNER_W_DIP - 2.0 * paint::FIELD_PAD_DIP) * s;
        let fv = ed.field.view(avail, |t| {
            measure(&self.gpu.dwrite, &self.fonts.body, t).unwrap_or(0.0)
        });
        let is_edit = matches!(ed.mode, EditorMode::Edit { .. });
        let can_save = !ed.field.text().trim().is_empty();
        let (rgb, hover) = (ed.rgb, ed.hover);
        self.scene.paint_popup(
            &self.gpu,
            &self.fonts,
            Some((ed.x, ed.y, w as u32, h as u32)),
            &move |p, pw, ph| paint_editor(p, pw, ph, s, &fv, is_edit, can_save, rgb, hover),
        )
    }

    pub(super) fn tag_editor_hover(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(ed) = self.view2.tags.editor.as_mut() else {
            return Ok(false);
        };
        let hit = editor_hit(ed, x, y, self.scene.scale);
        if hit != ed.hover {
            ed.hover = hit;
            self.paint_tag_popup()?;
            self.request_frame();
        }
        Ok(true)
    }

    pub(super) fn tag_editor_click(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(ed) = self.view2.tags.editor.as_ref() else {
            return Ok(false);
        };
        let hit = editor_hit(ed, x, y, self.scene.scale);
        let (ed_x, ed_mode) = (ed.x, ed.mode.clone());
        let Some(hit) = hit else {
            if let Some(ed) = &self.view2.tags.editor {
                let (w, h) = editor_size(self.scene.scale);
                if x >= ed.x && x < ed.x + w && y >= ed.y && y < ed.y + h {
                    return Ok(true);
                }
            }
            self.dismiss_tag_popup()?;
            self.request_frame();
            return Ok(true);
        };
        match hit {
            EditorHit::Input => {
                let s = self.scene.scale;
                let lx = x - ed_x - (ED_PAD_DIP + paint::FIELD_PAD_DIP) * s;
                if let Some(ed) = &mut self.view2.tags.editor {
                    let i = ed.field.index_at(lx.max(0.0), |t| {
                        measure(&self.gpu.dwrite, &self.fonts.body, t).unwrap_or(0.0)
                    });
                    ed.field.select(i, i);
                }
                self.paint_tag_popup()?;
                self.request_frame();
            }
            EditorHit::Swatch(i) => {
                if let Some(ed) = &mut self.view2.tags.editor {
                    ed.rgb = PALETTE[i];
                }
                self.paint_tag_popup()?;
                self.request_frame();
            }
            EditorHit::Cancel => {
                self.dismiss_tag_popup()?;
                self.request_frame();
            }
            EditorHit::Save => self.commit_tag_editor()?,
            EditorHit::Delete => {
                if let EditorMode::Edit { id } = ed_mode {
                    self.delete_tag(&id)?;
                }
            }
        }
        Ok(true)
    }

    pub(super) fn tag_editor_key(
        &mut self,
        vk: VIRTUAL_KEY,
        ctrl: bool,
        shift: bool,
    ) -> Option<Result<bool>> {
        self.view2.tags.editor.as_ref()?;
        if vk == VK_RETURN {
            return Some(self.commit_tag_editor().map(|()| true));
        }
        if vk == VK_ESCAPE {
            return Some(
                self.dismiss_tag_popup()
                    .and_then(|()| self.request_frame_ok())
                    .map(|()| true),
            );
        }
        let Some(key) = super::edit_ctl::key_of(vk, ctrl) else {
            return Some(Ok(true));
        };
        let hwnd = self.hwnd;
        if let Some(ed) = &mut self.view2.tags.editor {
            ed.field.key(
                key,
                ctrl,
                shift,
                || clipboard::get_text(hwnd),
                |t| {
                    let _ = clipboard::set_text(hwnd, t);
                },
            );
        }
        Some(
            self.paint_tag_popup()
                .and_then(|()| self.request_frame_ok())
                .map(|()| true),
        )
    }

    pub(super) fn tag_editor_char(&mut self, ch: char) -> Option<Result<bool>> {
        self.view2.tags.editor.as_ref()?;
        if ch.is_control() {
            return Some(Ok(true));
        }
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        if let Some(ed) = &mut self.view2.tags.editor {
            ed.field.insert(s);
        }
        Some(
            self.paint_tag_popup()
                .and_then(|()| self.request_frame_ok())
                .map(|()| true),
        )
    }

    fn commit_tag_editor(&mut self) -> Result<()> {
        let Some(ed) = self.view2.tags.editor.take() else {
            return Ok(());
        };
        let name = ed.field.text().trim().to_owned();
        if name.is_empty() {
            self.view2.tags.editor = Some(ed);
            return Ok(());
        }
        match ed.mode {
            EditorMode::Create { assign_paths } => {
                if let Some(def) = self.view2.tags.store.create_tag(&name, ed.rgb) {
                    for p in assign_paths {
                        self.view2.tags.store.toggle(&p, &def.id);
                    }
                }
            }
            EditorMode::Edit { id } => {
                self.view2.tags.store.update_tag(&id, &name, ed.rgb);
            }
        }
        if let Err(e) = self.view2.tags.save() {
            self.flash = Some(e.to_string());
            self.dirty_status = true;
        }
        self.dismiss_tag_popup()?;
        if self.model.path.starts_with(TAG_PREFIX) {
            self.dirty_toolbar = true;
        }
        self.refresh_after_tag_change();
        self.request_frame_ok()
    }
}
