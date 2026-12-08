//! Status bar text, empty/notice overlays, toolbar button actions, and parent-path helpers.

use super::*;

impl App {
    /// Home card under a window point (only while Home is shown).
    pub(in crate::app) fn home_hit(&self, x: f32, y: f32) -> Option<usize> {
        if !self.is_home() {
            return None;
        }
        let lx = x - self.scene.list_x() as f32;
        let ly = y - self.scene.content_top() as f32;
        (lx >= 0.0 && ly >= 0.0)
            .then(|| home::hit(&self.home_cards, lx, ly))
            .flatten()
    }

    pub(in crate::app) fn status(&self) -> String {
        let n = self.model.entries.len();
        if self.is_home() {
            let base = crate::i18n::drives(self.drives.len());
            let opts = crate::display::opts();
            if opts.search_index {
                let extra = if opts.index_paused {
                    Some(crate::i18n::ts("Index paused"))
                } else if self.view2.index.battery_paused {
                    Some(crate::i18n::ts("Index paused (Battery Saver)"))
                } else if self.view2.index.used_fallback || self.view2.index.access_denied > 0 {
                    Some(crate::i18n::ts("Incomplete index"))
                } else {
                    None
                };
                if let Some(msg) = extra {
                    return format_status(base, msg);
                }
            }
            return base;
        }
        if let Some(xfer) = self.mtp_transfer_status() {
            return xfer;
        }
        if let Some(err) = &self.model.filter_error {
            return err.clone();
        }
        if let Some(q) = &self.model.searching {
            return match &self.model.state {
                LoadState::Loading => crate::i18n::searching(q, n),
                _ if self.model.is_at_search_cap() => crate::i18n::first_results(n),
                _ if self.sel.count() > 0 => crate::i18n::selected(self.sel.count(), n),
                _ => crate::i18n::results(n),
            };
        }
        let base = match &self.model.state {
            LoadState::Loading => crate::i18n::loading(n),
            LoadState::Ready if self.flash.is_some() => {
                return self.flash.clone().unwrap_or_default()
            }
            LoadState::Ready if !self.model.filter().is_empty() => {
                crate::i18n::matching(n, self.model.total())
            }
            LoadState::Ready
                if self
                    .model
                    .path
                    .eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL)
                    || luna_core::shell_ns::is_wsl_root(&self.model.path) =>
            {
                if self.sel.count() > 0 {
                    crate::i18n::selected(self.sel.count(), n)
                } else {
                    crate::i18n::items(n)
                }
            }
            LoadState::Ready if self.sel.count() > 0 => format_status(
                crate::i18n::selected(self.sel.count(), n),
                &self.folder_stats(),
            ),
            LoadState::Ready => format_status(crate::i18n::items(n), &self.folder_stats()),
            LoadState::Failed(_) => String::new(),
        };
        if let Some(git_info) = self.git_status_summary() {
            if base.is_empty() {
                git_info
            } else {
                format_status(base, &git_info)
            }
        } else {
            base
        }
    }

    pub(in crate::app) fn notice(&self) -> Option<String> {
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
            LoadState::Ready
                if self.model.entries.is_empty()
                    && self
                        .model
                        .path
                        .eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL) =>
            {
                Some("No network devices found".to_owned())
            }
            LoadState::Ready
                if self.model.entries.is_empty()
                    && luna_core::shell_ns::is_wsl_root(&self.model.path) =>
            {
                Some("No Linux distributions installed".to_owned())
            }
            LoadState::Ready if self.model.entries.is_empty() => {
                Some("This folder is empty".to_owned())
            }
            _ => None,
        }
    }

    pub(in crate::app) fn press(&mut self, button: Button) {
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
    pub(in crate::app) fn toggle_shortcuts(&mut self) {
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
pub(super) fn up_target(cur: &str) -> Option<String> {
    if cur == HOME {
        return None;
    }
    if cur == crate::recycle::RECYCLE_BIN
        || cur.starts_with(luna_core::tags::TAG_PREFIX)
        || cur.eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL)
        || luna_core::shell_ns::is_wsl_root(cur)
    {
        return Some(HOME.to_owned());
    }
    if luna_core::wpd_path::is_mtp_path(cur) {
        return luna_core::wpd_path::parent_mtp_path(cur).or_else(|| Some(HOME.to_owned()));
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
