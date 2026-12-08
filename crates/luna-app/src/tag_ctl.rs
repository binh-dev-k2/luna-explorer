//! Color tags controller: dynamic picker popup, `%LOCALAPPDATA%\Luna\tags.db` persistence,
//! virtual sidebar tag filter view, and tag delete handling.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::tag_ui::{paint_picker, picker_hit, picker_size, PickerHit, TagEditor, TagPopup};
use super::*;
use luna_core::tags::TagStore;
pub use luna_core::tags::TAG_PREFIX;

#[derive(Default)]
pub(super) struct TagState {
    pub store: TagStore,
    pub db_path: Option<PathBuf>,
    pub popup: Option<TagPopup>,
    pub editor: Option<TagEditor>,
    /// Lookup for active view: lowercase file/dir name (or path) -> assigned RGB tag colors.
    pub entry_tags: HashMap<String, Vec<(u8, u8, u8)>>,
    /// Parallel full paths when viewing a virtual `tag:<id>` filter.
    pub virtual_paths: Vec<String>,
}

impl TagState {
    pub fn load() -> Self {
        let db_path = TagStore::default_path();
        let store = db_path.as_deref().map(TagStore::load).unwrap_or_default();
        Self {
            store,
            db_path,
            popup: None,
            editor: None,
            entry_tags: HashMap::new(),
            virtual_paths: Vec::new(),
        }
    }

    pub fn save(&self) -> std::result::Result<(), luna_core::CoreError> {
        match &self.db_path {
            Some(p) => self.store.save(p),
            None => Ok(()),
        }
    }

    pub fn sync_folder(&mut self, dir: &str, entries: &[luna_core::FileEntry]) {
        self.entry_tags.clear();
        if self.store.is_empty() {
            return;
        }
        if dir.starts_with(TAG_PREFIX) {
            for (e, full) in entries.iter().zip(&self.virtual_paths) {
                let c = self.store.colors_for(full);
                if !c.is_empty() {
                    self.entry_tags.insert(e.name.to_lowercase(), c);
                }
            }
            return;
        }
        if dir.is_empty() || dir == HOME || dir == crate::recycle::RECYCLE_BIN {
            return;
        }
        self.entry_tags = self.store.colors_in_dir(dir);
    }

    pub fn ranks_in_dir(&self, dir: &str) -> HashMap<String, u8> {
        let mut out = HashMap::new();
        let defs = self.store.defs();
        for (name_lc, cols) in self.store.colors_in_dir(dir) {
            if let Some(first) = cols.first() {
                let rank = defs
                    .iter()
                    .position(|d| d.rgb == *first)
                    .unwrap_or(0)
                    .min(254) as u8;
                out.insert(name_lc, rank);
            }
        }
        out
    }

    pub fn sidebar_tags(&self) -> Vec<crate::sidebar::SidebarTag> {
        self.store
            .defs()
            .iter()
            .map(|d| crate::sidebar::SidebarTag {
                id: d.id.clone(),
                name: d.name.clone(),
                rgb: d.rgb,
                count: self.store.count(&d.id),
            })
            .collect()
    }

    pub fn tag_display_name(&self, id: &str) -> Option<String> {
        self.store.def(id).map(|d| crate::i18n::tr_owned(&d.name))
    }
}

impl App {
    pub(super) fn is_tag_view(&self) -> bool {
        self.model.path.starts_with(TAG_PREFIX)
    }

    pub(super) fn open_tag_view(&mut self, tag_id: &str) {
        let mut entries = Vec::new();
        let mut fulls = Vec::new();
        for p in self.view2.tags.store.paths_with(tag_id) {
            if let Ok(meta) = std::fs::metadata(&p) {
                let name = Path::new(&p)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.clone());
                let mut entry = luna_core::FileEntry::new(
                    name,
                    meta.is_dir(),
                    if meta.is_dir() { 0 } else { meta.len() },
                    0,
                    0,
                    if meta.is_dir() { 0x10 } else { 0x20 },
                );
                entry.parent =
                    luna_core::path::parent(&p).map(|par| std::sync::Arc::from(par.as_str()));
                entries.push(entry);
                fulls.push(p);
            }
        }
        self.view2.tags.virtual_paths = fulls;
        self.model
            .show_virtual_entries(&format!("{TAG_PREFIX}{tag_id}"), entries);
        self.view2.tags.virtual_paths =
            self.model.entries.iter().map(|e| e.full_path("")).collect();
        self.after_entries_ready();
        self.rebuild_sidebar();
    }

    pub(super) fn open_tag_picker(&mut self, x: f32, y: f32) -> Result<()> {
        let paths = self.action_target_paths();
        if paths.is_empty() {
            return Ok(());
        }
        let _ = self.dismiss_menu();
        self.end_edit()?;
        self.view2.tags.editor = None;
        let s = self.scene.scale;
        let (w, h) = picker_size(self.view2.tags.store.defs().len(), s);
        let px = x.clamp(
            8.0 * s,
            (self.scene.width as f32 - w - 8.0 * s).max(8.0 * s),
        );
        let py = y.clamp(
            8.0 * s,
            (self.scene.height as f32 - h - 8.0 * s).max(8.0 * s),
        );
        self.view2.tags.popup = Some(TagPopup {
            x: px,
            y: py,
            paths,
            hover: None,
        });
        self.paint_tag_popup()?;
        self.request_frame_ok()
    }

    pub(super) fn dismiss_tag_popup(&mut self) -> Result<()> {
        let had = self.view2.tags.popup.take().is_some() || self.view2.tags.editor.take().is_some();
        if had {
            self.scene
                .paint_popup(&self.gpu, &self.fonts, None, &|_, _, _| {})?;
        }
        Ok(())
    }

    pub(super) fn paint_tag_popup(&self) -> Result<()> {
        if let Some(ed) = &self.view2.tags.editor {
            return self.paint_tag_editor(ed);
        }
        let Some(pop) = &self.view2.tags.popup else {
            return self
                .scene
                .paint_popup(&self.gpu, &self.fonts, None, &|_, _, _| {});
        };
        let s = self.scene.scale;
        let defs = self.view2.tags.store.defs().to_vec();
        let (w, h) = picker_size(defs.len(), s);
        let store = self.view2.tags.store.clone();
        let paths = pop.paths.clone();
        let hover = pop.hover;
        let px = pop.x.clamp(
            8.0 * s,
            (self.scene.width as f32 - w - 8.0 * s).max(8.0 * s),
        );
        let py = pop.y.clamp(
            8.0 * s,
            (self.scene.height as f32 - h - 8.0 * s).max(8.0 * s),
        );
        self.scene.paint_popup(
            &self.gpu,
            &self.fonts,
            Some((px, py, w as u32, h as u32)),
            &move |p, pw, ph| paint_picker(p, pw, ph, s, &defs, &store, &paths, hover),
        )
    }

    pub(super) fn tag_popup_hover(&mut self, x: f32, y: f32) -> Result<bool> {
        if self.view2.tags.editor.is_some() {
            return self.tag_editor_hover(x, y);
        }
        let n_defs = self.view2.tags.store.defs().len();
        let Some(pop) = self.view2.tags.popup.as_mut() else {
            return Ok(false);
        };
        let hit = picker_hit(pop, n_defs, x, y, self.scene.scale);
        if hit != pop.hover {
            pop.hover = hit;
            self.paint_tag_popup()?;
            self.request_frame();
        }
        Ok(true)
    }

    pub(super) fn tag_popup_click(&mut self, x: f32, y: f32) -> Result<bool> {
        if self.view2.tags.editor.is_some() {
            return self.tag_editor_click(x, y);
        }
        let n_defs = self.view2.tags.store.defs().len();
        let Some(pop) = self.view2.tags.popup.as_ref() else {
            return Ok(false);
        };
        let hit = picker_hit(pop, n_defs, x, y, self.scene.scale);
        let (px, py, paths) = (pop.x, pop.y, pop.paths.clone());
        let Some(hit) = hit else {
            self.dismiss_tag_popup()?;
            self.request_frame();
            return Ok(true);
        };
        match hit {
            PickerHit::NewTag => return self.open_tag_creator(px, py, paths).map(|()| true),
            PickerHit::Edit(i) => {
                if let Some(id) = self.view2.tags.store.defs().get(i).map(|d| d.id.clone()) {
                    return self.open_tag_editor(px, py, &id).map(|()| true);
                }
                return Ok(true);
            }
            PickerHit::Delete(i) => {
                if let Some(id) = self.view2.tags.store.defs().get(i).map(|d| d.id.clone()) {
                    return self.delete_tag(&id).map(|()| true);
                }
                return Ok(true);
            }
            PickerHit::Row(i) => {
                let Some(tag_id) = self.view2.tags.store.defs().get(i).map(|d| d.id.clone()) else {
                    return Ok(true);
                };
                let all_tagged = !paths.is_empty()
                    && paths.iter().all(|p| self.view2.tags.store.has(p, &tag_id));
                for p in &paths {
                    let has = self.view2.tags.store.has(p, &tag_id);
                    if all_tagged || !has {
                        self.view2.tags.store.toggle(p, &tag_id);
                    }
                }
            }
        }
        if let Err(e) = self.view2.tags.save() {
            self.flash = Some(e.to_string());
            self.dirty_status = true;
        }
        self.dismiss_tag_popup()?;
        self.refresh_after_tag_change();
        self.request_frame();
        Ok(true)
    }

    pub(super) fn delete_tag(&mut self, id: &str) -> Result<()> {
        if !self.view2.tags.store.delete_tag(id) {
            return Ok(());
        }
        if let Err(e) = self.view2.tags.save() {
            self.flash = Some(e.to_string());
            self.dirty_status = true;
        }
        self.view2.tags.editor = None;
        if self
            .model
            .path
            .strip_prefix(TAG_PREFIX)
            .is_some_and(|t| t.eq_ignore_ascii_case(id))
        {
            self.dismiss_tag_popup()?;
            self.navigate(HOME.to_owned(), true);
            return self.request_frame_ok();
        }
        if let Some(pop) = &mut self.view2.tags.popup {
            pop.hover = None;
        }
        self.refresh_after_tag_change();
        self.paint_tag_popup()?;
        self.request_frame_ok()
    }

    pub(super) fn refresh_after_tag_change(&mut self) {
        if let Some(cur_tag) = self.model.path.strip_prefix(TAG_PREFIX).map(str::to_owned) {
            self.open_tag_view(&cur_tag);
        } else {
            self.view2
                .tags
                .sync_folder(&self.model.path, &self.model.entries);
            self.model.tag_ranks = self.view2.tags.ranks_in_dir(&self.model.path);
            if self.model.sort == luna_core::sort::SortKey::Tag {
                self.model.resort();
            }
            self.rebuild_sidebar();
            self.dirty_list = true;
            self.dirty_chrome = true;
        }
    }
}
