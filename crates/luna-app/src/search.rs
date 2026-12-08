//! Search box: focus, syntax (plain, wildcard, re:), scope menu, grouping, export, and cancel.

use super::*;
use crate::app::edit_ctl::key_of;
use crate::textfield::FieldKey;
use luna_core::search_query::{SearchQuery, SearchScope};

#[path = "search_export.rs"]
mod export;

impl App {
    pub(super) fn focus_search(&mut self, on: bool) {
        if on {
            let cur = self
                .model
                .searching
                .as_deref()
                .unwrap_or(self.model.filter())
                .to_owned();
            if self.view2.search_field.text() != cur {
                self.view2.search_field.set_text(&cur);
            }
        } else {
            let n = self.view2.search_field.text().chars().count();
            self.view2.search_field.select(n, n);
        }
        if self.search_active != on && !self.is_home() {
            self.search_active = on;
            self.dirty_toolbar = true;
            if !on && self.model.filter_error.is_some() {
                let _ = self
                    .scene
                    .paint_popup(&self.gpu, &self.fonts, None, &|_, _, _| {});
            }
        }
    }

    /// `Ctrl+Shift+F`: switches search scope to subfolders and focuses the search box.
    pub(super) fn start_subfolder_search(&mut self) -> Result<()> {
        if self.is_home() {
            return Ok(());
        }
        self.model.search_scope = SearchScope::Subfolders;
        self.focus_search(true);
        let q = self
            .model
            .searching
            .clone()
            .unwrap_or_else(|| self.model.filter().to_owned());
        if !q.trim().is_empty() && self.model.searching.is_none() {
            return self.deep_search(q.trim());
        }
        self.dirty_toolbar = true;
        self.request_frame_ok()
    }

    /// Replaces the live folder filter (used by UI Automation `IValueProvider::SetValue`).
    pub(super) fn set_search_query(&mut self, query: &str) -> Result<()> {
        if self.is_home() {
            return Ok(());
        }
        if self.model.searching.take().is_some() {
            let path = self.model.path.clone();
            self.navigate(path, false);
        }
        self.view2.search_field.set_text(query);
        self.apply_filter(query);
        self.request_frame_ok()
    }

    /// Applies the query (validating regex / wildcard syntax), resetting selection and scroll.
    pub(super) fn apply_filter(&mut self, query: &str) {
        self.model.set_filter(query);
        if self.is_recycle() {
            self.sync_recycle_view();
        }
        self.rebuild_groups();
        self.sel.reset(self.model.entries.len());
        self.hover = None;
        self.vp.jump_to(0.0);
        self.dirty_list = true;
        self.dirty_chrome = true;
    }

    /// Enter in the search box: runs Subfolder or Everywhere index search (streams in batches).
    pub(super) fn deep_search(&mut self, query: &str) -> Result<()> {
        if self.is_home() || self.is_recycle() {
            return Ok(());
        }
        if let Err(err) = SearchQuery::parse(query) {
            self.model.filter_error = Some(err);
            self.dirty_chrome = true;
            self.paint_search_error()?;
            return self.request_frame_ok();
        }
        if self.model.search_scope == SearchScope::CurrentFolder {
            self.model.search_scope = SearchScope::Subfolders;
        }
        let scope = self.model.search_scope;
        if scope == SearchScope::Everywhere && !crate::display::opts().search_index {
            self.flash = Some(crate::i18n::ts("Enable Search index in Settings").to_owned());
            self.dirty_status = true;
            return self.request_frame_ok();
        }
        self.remember_search(query);
        self.search_active = false;
        let idx = (scope == SearchScope::Everywhere).then_some(&self.view2.index.index);
        self.model.search(query, scope, idx, self.listing_notify());
        self.sel.reset(0);
        self.hover = None;
        self.edit.reset();
        self.clear_thumb_queue();
        self.vp.count = 0;
        self.vp.jump_to(0.0);
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    /// Esc after a recursive/global search: cancels if running, else returns to the folder.
    pub(super) fn end_deep_search(&mut self) -> Result<()> {
        if self.model.cancel_search() {
            self.rebuild_groups();
            self.sel.reset(self.model.entries.len());
            self.dirty_list = true;
            self.dirty_chrome = true;
            return self.request_frame_ok();
        }
        let path = self.model.path.clone();
        self.navigate(path, false);
        self.request_frame_ok()
    }

    /// Characters typed while the search box has focus.
    pub(super) fn search_char(&mut self, ch: char) -> Result<bool> {
        if ch.is_control() {
            return Ok(true);
        }
        if self.model.searching.is_some() {
            let q = self.model.searching.take().unwrap_or_default();
            let path = self.model.path.clone();
            self.navigate(path, false);
            self.search_active = true;
            self.view2.search_field.set_text(&q);
        }
        self.view2.search_field.insert(ch.encode_utf8(&mut [0; 4]));
        let q = self.view2.search_field.text().to_owned();
        self.apply_filter(&q);
        self.paint_search_error()?;
        self.request_frame_ok().map(|()| true)
    }

    pub(super) fn paint_search_error(&mut self) -> Result<()> {
        if self.menu.is_some() || !self.edit.suggest.is_empty() || self.overlay_open() {
            return Ok(());
        }
        let Some(err) = self.model.filter_error.clone() else {
            return self
                .scene
                .paint_popup(&self.gpu, &self.fonts, None, &|_, _, _| {});
        };
        let s = self.scene.scale;
        let (x0, x1) = crate::layout::search_box_x(self.scene.width as f32, s);
        let tw = luna_ui::measure(&self.gpu.dwrite, &self.fonts.body, &err).unwrap_or(0.0);
        let w = (x1 - x0)
            .max(tw + 24.0 * s)
            .min(self.scene.width as f32 - 16.0 * s);
        let px0 = (x1 - w).max(8.0 * s);
        let h = 34.0 * s;
        let y = if self.scene.toolbar_bottom() {
            (self.scene.toolbar_y() as f32 - h - 2.0 * s).max(0.0)
        } else {
            (self.scene.toolbar_y() + self.scene.toolbar_row_h()) as f32 + 2.0 * s
        };
        let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
            let pal = luna_ui::theme::palette();
            p.draw_card(
                luna_render::px_rect(0.0, 0.0, w, h),
                6.0 * s,
                pal.overlay_bg,
                pal.danger,
            );
            p.text_raw(
                &err,
                &p.fonts.body,
                luna_render::px_rect(10.0 * s, 0.0, w - 10.0 * s, h),
                pal.danger,
            );
        };
        self.scene.paint_popup(
            &self.gpu,
            &self.fonts,
            Some((px0, y, w.ceil() as u32, h.ceil() as u32)),
            &paint,
        )
    }

    pub(super) fn open_containing_selected(&mut self) {
        let Some(i) = self.sel.single().or(self.sel.focus) else {
            return;
        };
        let Some(full) = self.entry_full_path(i) else {
            return;
        };
        let Some(parent) = path::parent(&full) else {
            return;
        };
        let name = full.rsplit('\\').next().unwrap_or("").to_owned();
        self.navigate(parent, true);
        self.restore = Some(Restore {
            offset: 0.0,
            names: vec![name.clone()],
            focus: Some(name),
            reveal: true,
        });
    }

    pub(super) fn hide_selected_results(&mut self) {
        let mut idx = self.sel.indices();
        if idx.is_empty() {
            idx.extend(self.sel.focus);
        }
        idx.sort_unstable_by(|a, b| b.cmp(a));
        for i in idx {
            self.model.hide_search_entry(i);
        }
        self.rebuild_groups();
        self.sel.reset(self.model.entries.len());
        self.vp.count = self.virtual_rows();
        self.dirty_list = true;
        self.dirty_chrome = true;
    }

    /// Editing keys while the search box has focus.
    pub(super) fn search_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool) -> Option<Result<bool>> {
        if vk == VK_ESCAPE {
            self.view2.search_field.set_text("");
            self.search_active = false;
            self.model.filter_error = None;
            if let Err(e) = self.paint_search_error() {
                return Some(Err(e));
            }
            if self.model.searching.is_some() {
                return Some(self.end_deep_search().map(|()| true));
            }
            self.apply_filter("");
            return Some(self.request_frame_ok().map(|()| true));
        }
        let q_cur = self
            .model
            .searching
            .clone()
            .unwrap_or_else(|| self.model.filter().to_owned());
        if self.view2.search_field.text() != q_cur {
            self.view2.search_field.set_text(&q_cur);
        }
        if vk == VK_RETURN && !q_cur.trim().is_empty() {
            return Some(self.deep_search(q_cur.trim()).map(|()| true));
        }
        if vk == VK_RETURN || vk == VK_DOWN {
            self.focus_search(false);
            if !self.model.entries.is_empty() {
                return Some(
                    self.change_selection(|s| s.click(0), Some(0))
                        .map(|()| true),
                );
            }
            return Some(self.request_frame_ok().map(|()| true));
        }
        let Some(key) = key_of(vk, ctrl) else {
            return Some(Ok(true));
        };
        // SAFETY: Reads Shift key state on this UI thread for text selection extension.
        let shift = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) < 0 };
        let hwnd = self.hwnd;
        let res = self.view2.search_field.key(
            key,
            ctrl,
            shift,
            || luna_core::clipboard::get_text(hwnd),
            |t| {
                let _ = luna_core::clipboard::set_text(hwnd, t);
            },
        );
        match res {
            FieldKey::Moved => {
                self.dirty_toolbar = true;
                Some(self.request_frame_ok().map(|()| true))
            }
            FieldKey::Edited => {
                if self.model.searching.is_some() {
                    self.model.searching = None;
                    let p = self.model.path.clone();
                    self.navigate(p, false);
                    self.search_active = true;
                }
                let q = self.view2.search_field.text().to_owned();
                self.apply_filter(&q);
                if let Err(e) = self.paint_search_error() {
                    return Some(Err(e));
                }
                Some(self.request_frame_ok().map(|()| true))
            }
            _ => Some(Ok(true)),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::edit_ctl::key_of;
    use crate::textfield::{FieldKey, Key, TextField};
    use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

    #[test]
    fn ctrl_a_selects_all_in_search_and_address_fields() {
        let vk_a = VIRTUAL_KEY(u16::from(b'A'));
        assert_eq!(key_of(vk_a, true), Some(Key::SelectAll));
        let mut f = TextField::new("re:*.rs");
        f.select(2, 2);
        assert!(f.selection().is_none());
        let out = f.key(Key::SelectAll, true, false, || None, |_| {});
        assert_eq!(out, FieldKey::Moved);
        assert_eq!(f.selection(), Some((0, 7)));
    }
}
