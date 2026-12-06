//! Toolbar and content header painting.

use super::view::local_hour;
use super::*;

impl App {
    pub(super) fn render(&mut self) -> Result<()> {
        if self.holding_frame() {
            return Ok(());
        }
        self.sync_watchers();
        if self.dirty_list {
            self.vp.row_h = self.row_height();
            self.vp.count = self.virtual_rows();
            self.vp.reclamp();
            self.scene.invalidate_list(self.vp.content_height())?;
            self.dirty_list = false;
        }
        if self.dirty_chrome {
            self.paint_toolbar()?;
            self.paint_content_header()?;
            self.scene.set_home_mode(self.is_home())?;
            self.scene
                .set_notice(&self.gpu, &self.fonts, self.notice().as_deref())?;
            self.paint_sidebar()?;
            self.paint_status()?;
            self.paint_preview()?;
            self.paint_tabs()?;
            self.paint_overlay()?;
        } else {
            if self.dirty_toolbar {
                self.paint_toolbar()?;
            }
            if self.dirty_header {
                self.paint_content_header()?;
            }
            if self.dirty_status {
                self.paint_status()?;
            }
            if self.dirty_preview {
                self.paint_preview()?;
            }
            if self.dirty_tabs {
                self.paint_tabs()?;
            }
        }
        self.dirty_chrome = false;
        self.dirty_toolbar = false;
        self.dirty_header = false;
        self.dirty_status = false;
        self.dirty_preview = false;
        self.dirty_tabs = false;
        if self.is_columns_view() {
            self.paint_miller_list()?;
            let zero_vp = Viewport::new(self.vp.row_h, 0, self.vp.height);
            self.scene.sync_thumb(&self.gpu, &self.fonts, &zero_vp)?;
            // SAFETY: Commits this thread's pending composition changes.
            let res = unsafe { self.gpu.dcomp.Commit() };
            crate::bench_mark("first_commit");
            self.sync_uia();
            return res;
        }
        let recycle = (self.model.path == crate::recycle::RECYCLE_BIN)
            .then_some(self.recycle.visible.as_slice());
        let special = self.is_home() || self.is_recycle();
        let style = row_style(
            &self.sel,
            self.view,
            self.grid(),
            self.vp.row_h,
            self.scene.list_w(),
            self.hover,
            self.drag.drop_row,
            self.edit.rename_view(),
            &self.model.path,
            recycle,
            self.view2.active_groups(self.view, special),
            (!self.is_recycle()).then_some(&self.view2.dirsize.current),
            (!self.is_recycle()).then_some(&self.view2.tags.entry_tags),
        );
        self.scene.sync_list(
            &self.fonts,
            &self.icons,
            &self.model.entries,
            &self.vp,
            &style,
        )?;
        self.scene.sync_thumb(&self.gpu, &self.fonts, &self.vp)?;
        self.send_thumb_requests();
        // SAFETY: Commits this thread's pending composition changes.
        let res = unsafe { self.gpu.dcomp.Commit() };
        crate::bench_mark("first_commit");
        self.sync_uia();
        res
    }

    pub(super) fn paint_toolbar(&mut self) -> Result<()> {
        let enabled = [
            self.history.can_back(),
            self.history.can_forward(),
            up_target(&self.model.path).is_some(),
            true,
        ];
        let cur = self.model.path.clone();
        let tag_label = cur
            .strip_prefix(luna_core::tags::TAG_PREFIX)
            .and_then(|id| self.view2.tags.tag_display_name(id));
        self.scene.paint_toolbar(
            &self.gpu,
            &self.fonts,
            &cur,
            enabled,
            (
                self.model
                    .searching
                    .as_deref()
                    .unwrap_or(self.model.filter()),
                self.search_active,
            ),
            self.hot,
            self.edit.address_view(),
            tag_label.as_deref(),
        )
    }

    /// Home page, or the folder summary + column header.
    pub(super) fn paint_content_header(&mut self) -> Result<()> {
        if self.is_home() {
            let page = crate::scene::HomePage {
                cards: &self.home_cards,
                sections: &self.home_sections,
                hover: self.home_hover,
                greeting: home::greeting(local_hour()),
            };
            return self
                .scene
                .paint_home(&self.gpu, &self.fonts, &self.icons, &page);
        }
        let summary = self.summary();
        let actionbar = self.actionbar_state();
        self.scene.paint_header(
            &self.gpu,
            &self.fonts,
            self.model.sort,
            self.model.descending,
            &summary,
            &actionbar,
            self.header_hot,
        )
    }

    /// Tracks which toolbar control / column header is under the pointer and repaints only
    /// that strip when it changes.
    pub(super) fn update_hot(&mut self, x: f32, y: f32) -> Result<()> {
        if self.drag_grab.is_some() {
            return Ok(());
        }
        let hit = if x >= 0.0 && y >= 0.0 {
            self.hit(x, y)
        } else {
            Hit::Nothing
        };
        let (button, crumb) = match hit {
            Hit::Button(b) => (Some(b), None),
            Hit::Crumb(i) => (None, Some(i)),
            _ => (None, None),
        };
        let header = match hit {
            Hit::Header(k) if !self.is_home() => Some(k),
            _ => None,
        };
        if button != self.hot.button || crumb != self.hot.crumb {
            self.hot = paint::Hot {
                button,
                crumb,
                pressed: false,
            };
            self.dirty_toolbar = true;
        }
        let status = match hit {
            Hit::ViewButton(v) => Some(v),
            _ => None,
        };
        let tab_hot = match hit {
            Hit::Tab(t) => Some(t),
            _ => None,
        };
        if tab_hot != self.tab_hot {
            self.tab_hot = tab_hot;
            self.dirty_tabs = true;
        }
        let split_hot = hit == Hit::SplitToggle;
        if split_hot != self.split_hot {
            self.split_hot = split_hot;
            self.dirty_status = true;
        }
        let preview_hot = hit == Hit::PreviewToggle;
        if preview_hot != self.preview_hot {
            self.preview_hot = preview_hot;
            self.dirty_status = true;
        }
        let action_hot = match hit {
            Hit::ActionBar(a) if !self.is_home() => Some(a),
            _ => None,
        };
        if action_hot != self.view2.action_hot {
            self.view2.action_hot = action_hot;
            self.dirty_header = true;
        }
        let group_hot = hit == Hit::GroupToggle;
        if group_hot != self.view2.group_hot {
            self.view2.group_hot = group_hot;
            self.dirty_status = true;
        }
        let slider_hot = hit == Hit::ThumbSlider;
        if slider_hot != self.view2.slider_hot {
            self.view2.slider_hot = slider_hot;
            self.dirty_status = true;
        }
        if status != self.status_hot {
            self.status_hot = status;
            self.dirty_status = true;
        }
        if header != self.header_hot {
            self.header_hot = header;
            self.dirty_header = true;
        }
        if self.dirty_toolbar || self.dirty_header || self.dirty_status || self.dirty_tabs {
            self.render()?;
        }
        Ok(())
    }

    /// Home card under a window point (only while Home is shown).
    pub(super) fn home_hit(&self, x: f32, y: f32) -> Option<usize> {
        if !self.is_home() {
            return None;
        }
        let (lx, ly) = (
            x - self.scene.list_x() as f32,
            y - self.scene.toolbar_h() as f32,
        );
        if lx < 0.0 || ly < 0.0 {
            return None;
        }
        home::hit(&self.home_cards, lx, ly)
    }

    pub(super) fn status(&self) -> String {
        let n = self.model.entries.len();
        if self.is_home() {
            return crate::i18n::drives(self.drives.len());
        }
        if let Some(q) = &self.model.searching {
            return match &self.model.state {
                LoadState::Loading => crate::i18n::searching(q, n),
                _ if n >= crate::model::SEARCH_MAX => crate::i18n::first_results(n),
                _ if self.sel.count() > 0 => crate::i18n::selected(self.sel.count(), n),
                _ => crate::i18n::results(n),
            };
        }
        match &self.model.state {
            LoadState::Loading => crate::i18n::loading(n),
            LoadState::Ready if self.flash.is_some() => self.flash.clone().unwrap_or_default(),
            LoadState::Ready if !self.model.filter().is_empty() => {
                crate::i18n::matching(n, self.model.total())
            }
            LoadState::Ready if self.sel.count() > 0 => format_status(
                crate::i18n::selected(self.sel.count(), n),
                &self.folder_stats(),
            ),
            LoadState::Ready => format_status(crate::i18n::items(n), &self.folder_stats()),
            LoadState::Failed(_) => String::new(),
        }
    }

    pub(super) fn notice(&self) -> Option<String> {
        if self.is_home() {
            return None;
        }
        match &self.model.state {
            LoadState::Failed(msg) => Some(msg.clone()),
            LoadState::Loading
                if self.model.entries.is_empty() && self.model.searching.is_some() =>
            {
                Some("Searching\u{2026}".to_owned())
            }
            LoadState::Loading if self.model.entries.is_empty() => {
                Some("Loading\u{2026}".to_owned())
            }
            LoadState::Ready if self.model.entries.is_empty() && self.model.searching.is_some() => {
                Some("Nothing found in this folder or its subfolders".to_owned())
            }
            LoadState::Ready
                if self.model.entries.is_empty() && !self.model.filter().is_empty() =>
            {
                Some(crate::i18n::no_match(self.model.filter()))
            }
            LoadState::Ready if self.model.entries.is_empty() && self.is_recycle() => {
                Some("Recycle Bin is empty".to_owned())
            }
            LoadState::Ready if self.model.entries.is_empty() && self.is_tag_view() => {
                Some("No items with this tag".to_owned())
            }
            LoadState::Ready if self.model.entries.is_empty() && self.is_zip_view() => {
                Some(crate::i18n::ts("Read-only ZIP archive").to_owned())
            }
            LoadState::Ready if self.model.entries.is_empty() => {
                Some("This folder is empty".to_owned())
            }
            _ => None,
        }
    }

    pub(super) fn press(&mut self, button: Button) {
        let cur = self.model.path.clone();
        match button {
            Button::Back => {
                if let Some(p) = self.history.go_back(cur) {
                    self.navigate(p, false);
                }
            }
            Button::Forward => {
                if let Some(p) = self.history.go_forward(cur) {
                    self.navigate(p, false);
                }
            }
            Button::Up => {
                if let Some(p) = up_target(&cur) {
                    self.navigate(p, true);
                }
            }
            Button::Refresh => self.navigate(cur, false),
            Button::Help => self.toggle_shortcuts(),
            Button::Settings => self.toggle_settings(),
        }
    }

    /// F1 / toolbar help button.
    pub(super) fn toggle_shortcuts(&mut self) {
        self.shortcuts_open = !self.shortcuts_open;
        self.settings_open = false;
        self.dirty_chrome = true;
    }
}

/// Combines the item/selection prefix with folder stats for the footer bar.
fn format_status(lead: String, stats: &str) -> String {
    format!("{lead} \u{2022} {stats}")
}

/// Up from a folder goes to its parent; up from a drive, share root or Recycle Bin goes to Home.
fn up_target(cur: &str) -> Option<String> {
    if cur == HOME {
        return None;
    }
    if cur == crate::recycle::RECYCLE_BIN || cur.starts_with(luna_core::tags::TAG_PREFIX) {
        return Some(HOME.to_owned());
    }
    path::parent(cur).or_else(|| Some(HOME.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::format_status;
    use crate::i18n::{items, selected, set_lang, stats, Lang};

    #[test]
    fn footer_status_combines_items_and_folder_stats() {
        set_lang(Lang::Vietnamese);
        assert_eq!(
            format_status(items(17), &stats("2.2 MB", 1, 16)),
            "17 mục \u{2022} 2.2 MB \u{2022} 1 tệp \u{2022} 16 thư mục"
        );
        assert_eq!(
            format_status(selected(2, 17), &stats("2.2 MB", 1, 16)),
            "Đã chọn 2 / 17 \u{2022} 2.2 MB \u{2022} 1 tệp \u{2022} 16 thư mục"
        );
        set_lang(Lang::English);
        assert_eq!(
            format_status(items(17), &stats("2.2 MB", 1, 16)),
            "17 items \u{2022} 2.2 MB \u{2022} 1 file \u{2022} 16 folders"
        );
    }
}
