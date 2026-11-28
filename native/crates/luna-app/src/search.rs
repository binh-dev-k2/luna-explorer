//! Search box: focus, typing and filtering of the current folder.

use super::*;

impl App {
    pub(super) fn focus_search(&mut self, on: bool) {
        if self.search_active != on && !self.is_home() {
            self.search_active = on;
            self.dirty_toolbar = true;
        }
    }

    /// Applies the query, resetting selection and scroll.
    fn apply_filter(&mut self, query: &str) {
        self.model.set_filter(query);
        self.sel.reset(self.model.entries.len());
        self.hover = None;
        self.vp.jump_to(0.0);
        self.dirty_list = true;
        self.dirty_chrome = true;
    }

    /// Characters typed while the search box has focus.
    pub(super) fn search_char(&mut self, ch: char) -> Result<bool> {
        if ch.is_control() {
            return Ok(true);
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
