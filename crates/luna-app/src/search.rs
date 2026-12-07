//! Search box: focus, typing and filtering of the current folder.

use super::*;

impl App {
    pub(super) fn focus_search(&mut self, on: bool) {
        if self.search_active != on && !self.is_home() {
            self.search_active = on;
            self.dirty_toolbar = true;
        }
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
        self.apply_filter(query);
        self.render()
    }

    /// Applies the query, resetting selection and scroll.
    fn apply_filter(&mut self, query: &str) {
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

    /// Enter in the search box: search every subfolder (results stream into the list).
    pub(super) fn deep_search(&mut self, query: &str) -> Result<()> {
        if self.is_home() || self.is_recycle() {
            return Ok(());
        }
        self.remember_search(query);
        self.search_active = false;
        self.model.search(query, self.listing_notify());
        self.sel.reset(0);
        self.hover = None;
        self.edit.reset();
        self.clear_thumb_queue();
        self.vp.count = 0;
        self.vp.jump_to(0.0);
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.render()
    }

    /// Esc after a recursive search: back to the folder listing.
    pub(super) fn end_deep_search(&mut self) -> Result<()> {
        let path = self.model.path.clone();
        self.navigate(path, false);
        self.render()
    }

    /// Characters typed while the search box has focus.
    pub(super) fn search_char(&mut self, ch: char) -> Result<bool> {
        if ch.is_control() {
            return Ok(true);
        }
        if self.model.searching.is_some() {
            // Typing again after a recursive search goes back to filtering this folder.
            let q = self.model.searching.take().unwrap_or_default();
            let path = self.model.path.clone();
            self.navigate(path, false);
            self.search_active = true;
            self.apply_filter(&format!("{q}{ch}"));
            return self.render().map(|()| true);
        }
        let mut q = self.model.filter().to_owned();
        q.push(ch);
        self.apply_filter(&q);
        self.render().map(|()| true)
    }

    /// Editing keys while the search box has focus. Returns `None` for keys it does not use.
    pub(super) fn search_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool) -> Option<Result<bool>> {
        let mut q = self.model.filter().to_owned();
        match vk {
            VK_BACK if ctrl => {
                let keep = q.trim_end().rfind(' ').map_or(0, |i| i + 1);
                q.truncate(keep);
            }
            VK_BACK => {
                q.pop();
            }
            VK_ESCAPE => {
                q.clear();
                self.search_active = false;
                if self.model.searching.is_some() {
                    return Some(self.end_deep_search().map(|()| true));
                }
            }
            VK_RETURN if !q.trim().is_empty() && self.model.searching.is_none() => {
                return Some(self.deep_search(q.trim()).map(|()| true));
            }
            VK_RETURN | VK_DOWN => {
                self.search_active = false;
                self.dirty_toolbar = true;
                if !self.model.entries.is_empty() {
                    return Some(
                        self.change_selection(|s| s.click(0), Some(0))
                            .map(|()| true),
                    );
                }
                return Some(self.render().map(|()| true));
            }
            _ => return None,
        }
        self.apply_filter(&q);
        Some(self.render().map(|()| true))
    }
}
