//! Applies Settings choices and live side effects across panes, caches, and views.

use super::settings_ctl::DensitySnapshot;
use super::*;
use crate::display;
use crate::settings_panel::Choice;

impl App {
    /// Applies one choice everywhere it shows, then saves.
    pub(super) fn apply_choice(&mut self, choice: Choice) -> Result<()> {
        let old = display::opts();
        let mut d = old;
        match choice {
            Choice::StartupMode(m) => d.startup_mode = m,
            Choice::PerFolderSort(b) => d.per_folder_sort = b,
            Choice::PerFolderView(b) => d.per_folder_view = b,
            Choice::Theme(m) => d.theme = m,
            Choice::Density(den) => d.density = den,
            Choice::VisualEffects(b) => d.visual_effects = b,
            Choice::SmoothScroll(b) => d.smooth_scroll = b,
            Choice::ReduceMotion(b) => d.reduce_motion = b,
            Choice::ShowHomeRecent(b) => d.show_home_recent = b,
            Choice::ShowSidebarTags(b) => {
                d.show_sidebar_tags = b;
                let bit = 1u8 << (crate::display::SidebarSectionId::Tags as u8);
                if b {
                    d.sidebar_hidden_mask &= !bit;
                } else {
                    d.sidebar_hidden_mask |= bit;
                }
            }
            Choice::DirSizes(b) => d.dir_sizes = b,
            Choice::View(v) => d.view = v,
            Choice::Hidden(b) => d.hidden = b,
            Choice::Extensions(b) => d.extensions = b,
            Choice::Thumbnails(b) => d.thumbnails = b,
            Choice::ThumbDiskCache(b) => d.thumb_disk_cache = b,
            Choice::ThumbCacheLimit(mb) => d.thumb_cache_limit_mb = mb,
            Choice::CloudStatus(b) => d.cloud_status = b,
            Choice::ToolbarBottom(b) => d.toolbar_bottom = b,
            Choice::InterceptShowInFolder(b) => d.intercept_show_in_folder = b,
            Choice::BrowseZip(b) => d.browse_zip = b,
            Choice::ShellExtensions(b) => d.shell_extensions = b,
            Choice::MenuQuickActions(b) => d.menu_quick_actions = b,
            Choice::PdfInternetThumbs(b) => d.pdf_internet_thumbs = b,
            Choice::QuickPreviewSpace(b) => d.quick_preview_space = b,
            Choice::AutoPreviewPane(b) => d.auto_preview_pane = b,
            Choice::OfficePreviewHandler(b) => d.office_preview_handler = b,
            Choice::PreviewTextSize(sz) => d.preview_text_size = sz,
            Choice::PreviewPretty(b) => d.preview_pretty = b,
            Choice::PreviewMarkdown(b) => d.preview_markdown = b,
            Choice::PreviewMuteVideo(b) => d.preview_mute_video = b,
            Choice::ConfirmRecycle(b) => d.confirm_recycle = b,
            Choice::Language(l) => d.lang = l,
            Choice::IndexSystemFolders(b) => d.index_system_folders = b,
            Choice::RememberHistory(b) => d.remember_history = b,
            Choice::GitStatus(b) => d.git_status = b,
            Choice::LauncherGlobal(b) => d.launcher_global_hotkey = b,
            Choice::ClearDirSizes => {
                self.view2.dirsize.clear_cache();
                self.flash = Some("Folder size cache cleared".to_owned());
                self.dirty_list = true;
                self.dirty_chrome = true;
                return self.request_frame_ok();
            }
            Choice::ClearThumbCache => {
                self.clear_disk_thumb_cache();
                self.flash = Some("Thumbnail disk cache cleared".to_owned());
                self.dirty_list = true;
                self.dirty_chrome = true;
                return self.request_frame_ok();
            }
            Choice::SearchIndex(on) => {
                self.set_search_index(on);
                self.sync_settings_springs(false);
                return self.request_frame_ok();
            }
            Choice::Autostart(on) => {
                self.set_autostart(on);
                self.refresh_system_display_opts();
                self.sync_settings_springs(false);
                return self.request_frame_ok();
            }
            Choice::DefaultFm(on) => {
                self.set_default_fm(on);
                return self.request_frame_ok();
            }
            Choice::RestoreExplorer => {
                self.restore_explorer();
                return self.request_frame_ok();
            }
            Choice::Install => {
                self.install_app();
                return self.request_frame_ok();
            }
            Choice::Updates => {
                self.update_clicked();
                return self.request_frame_ok();
            }
            Choice::ResetColumns => return self.reset_columns(),
            Choice::SidebarToggle(sec) => {
                let bit = 1u8 << (sec as u8);
                d.sidebar_hidden_mask ^= bit;
                if sec == crate::display::SidebarSectionId::Tags {
                    d.show_sidebar_tags = d.sidebar_shown(sec);
                }
            }
            Choice::SidebarMoveUp(sec) => {
                if let Some(i) = d.sidebar_order.iter().position(|&s| s == sec) {
                    if i > 0 {
                        d.sidebar_order.swap(i, i - 1);
                    }
                }
            }
            Choice::IndexPaused(paused) => {
                self.set_index_paused(paused);
                return self.request_frame_ok();
            }
            Choice::ExcludeFolder => {
                self.add_exclude_folder();
                return self.request_frame_ok();
            }
            Choice::ReincludeFolder(idx) => {
                self.reinclude_exclude_folder(idx);
                return self.request_frame_ok();
            }
            Choice::ResetExcludesRebuild => {
                self.reset_excludes_and_rebuild();
                return self.request_frame_ok();
            }
            Choice::RebuildIndex => {
                self.rebuild_index();
                return self.request_frame_ok();
            }
            Choice::ClearIndexOff => {
                self.clear_index_off();
                return self.request_frame_ok();
            }
            Choice::ClearTypedHistory => {
                self.clear_typed_history();
                self.flash = Some(crate::i18n::ts("Typed history cleared").to_owned());
                self.dirty_status = true;
                return self.request_frame_ok();
            }
            Choice::ClearSearchHistory => {
                self.clear_search_history();
                self.flash = Some(crate::i18n::ts("Search history cleared").to_owned());
                self.dirty_status = true;
                return self.request_frame_ok();
            }
            Choice::RecordHotkey => {
                self.recording_hotkey = !self.recording_hotkey;
                self.hotkey_msg = self.recording_hotkey.then(|| {
                    crate::i18n::ts("Press shortcut (Esc cancel, Backspace reset)").to_owned()
                });
                self.dirty_chrome = true;
                return self.request_frame_ok();
            }
            Choice::ResetHotkey => {
                self.apply_hotkey_spec(luna_core::hotkey::HotkeySpec::default());
                self.flash = Some(crate::i18n::ts("Launcher shortcut reset").to_owned());
                self.dirty_status = true;
                return self.request_frame_ok();
            }
            Choice::ClearGitTrust => {
                self.view2.git.trust.clear();
                self.view2.git.save_trust();
                self.sync_git_for_current_dir(false);
                self.dirty_list = true;
                self.dirty_status = true;
                self.flash = Some(crate::i18n::ts("Git trust list cleared").to_owned());
                return self.request_frame_ok();
            }
            Choice::UnhideLauncherItem(idx) => {
                if let Some(p) = self.view2.launcher_prefs.hidden.get(idx).cloned() {
                    self.view2.launcher_prefs.unhide(&p);
                    self.view2.save_launcher_prefs();
                    self.dirty_chrome = true;
                }
                return self.request_frame_ok();
            }
            Choice::ClearLauncherHidden => {
                self.view2.launcher_prefs.clear_hidden();
                self.view2.save_launcher_prefs();
                self.dirty_chrome = true;
                return self.request_frame_ok();
            }
            Choice::ClearAdminLog => {
                if let Some(p) = luna_core::admin_log::default_log_path() {
                    let _ = luna_core::admin_log::clear_log(&p);
                }
                self.flash = Some(crate::i18n::ts("Administrator log cleared").to_owned());
                self.dirty_chrome = true;
                return self.request_frame_ok();
            }
            Choice::RunBenchmark => {
                let idx = self.view2.index.index.clone();
                self.view2.bench.start(idx, self.hwnd);
                self.dirty_chrome = true;
                return self.request_frame_ok();
            }
            Choice::StopBenchmark => {
                self.view2.bench.stop();
                self.dirty_chrome = true;
                return self.request_frame_ok();
            }
            Choice::Tab(_) | Choice::Close => return Ok(()),
        }
        if d == old {
            return Ok(());
        }
        let snap = self.capture_density_snapshot();
        display::set(d);
        if let Err(e) = self.prefs.update(|s| d.store(s)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
        self.apply_display_diff(old, d, snap)
    }

    fn apply_display_diff(
        &mut self,
        old: display::Display,
        d: display::Display,
        snap: DensitySnapshot,
    ) -> Result<()> {
        if d.toolbar_bottom != old.toolbar_bottom {
            self.relayout()?;
        }
        if d.intercept_show_in_folder != old.intercept_show_in_folder {
            self.sync_default_fm_options();
        }
        if d.sidebar_order != old.sidebar_order || d.sidebar_hidden_mask != old.sidebar_hidden_mask
        {
            self.rebuild_sidebar();
            self.paint_sidebar()?;
        }
        if d.density != old.density {
            self.apply_density_change(old.density, d.density, snap)?;
        }
        if d.theme != old.theme || d.visual_effects != old.visual_effects {
            palette::set_mode(d.theme);
            palette::set_effects(d.visual_effects);
            self.apply_theme();
        }
        if d.smooth_scroll != old.smooth_scroll {
            luna_ui::viewport::set_smooth_scroll(d.smooth_scroll);
            if !d.smooth_scroll {
                self.vp.jump_to(self.vp.target);
            }
        }
        if d.reduce_motion != old.reduce_motion {
            luna_ui::motion::set_enabled(!d.reduce_motion);
        }
        self.sync_settings_springs(false);
        if d.lang != old.lang {
            crate::i18n::set_lang(d.lang);
            self.rebuild_sidebar();
        }
        if d.show_home_recent != old.show_home_recent {
            if d.show_home_recent && self.recent.is_empty() {
                self.load_recent();
            }
            self.rebuild_sidebar();
        }
        if d.show_sidebar_tags != old.show_sidebar_tags {
            self.rebuild_sidebar();
            self.paint_sidebar()?;
        }
        if d.dir_sizes != old.dir_sizes {
            if d.dir_sizes {
                self.view2
                    .dirsize
                    .schedule(&self.model.path, &self.model.entries, self.hwnd);
            } else {
                self.view2.dirsize.cancel_and_clear_current();
            }
        }
        if d.git_status != old.git_status {
            self.sync_git_for_current_dir(d.git_status);
            self.dirty_list = true;
            self.dirty_status = true;
        }
        if d.thumb_disk_cache != old.thumb_disk_cache
            || d.thumb_cache_limit_mb != old.thumb_cache_limit_mb
            || d.pdf_internet_thumbs != old.pdf_internet_thumbs
        {
            self.thumbs.sync_disk_config(
                d.thumb_disk_cache,
                d.thumb_cache_limit_mb,
                d.pdf_internet_thumbs,
            );
            if !d.thumb_disk_cache {
                self.thumbs.refresh_disk_bytes();
            }
            if d.pdf_internet_thumbs != old.pdf_internet_thumbs {
                self.clear_thumb_queue();
                self.icons.thumbs.clear();
                self.scene.force_thumb_repaint();
            }
        }
        if d.index_system_folders != old.index_system_folders && self.view2.index.enabled {
            if !d.index_system_folders {
                luna_core::index_rules::prune_index(
                    &mut self.view2.index.index,
                    true,
                    &self.prefs.index_excludes,
                );
                self.dirty_status = true;
            } else {
                self.rebuild_index();
            }
        }
        if !d.remember_history && old.remember_history {
            self.edit.suggest.clear();
        }
        if d.launcher_global_hotkey != old.launcher_global_hotkey {
            let spec = luna_core::hotkey::HotkeySpec::parse(&self.prefs.launcher_hotkey)
                .unwrap_or_default();
            launcher_ctl::sync_global_hotkey(self.hwnd, d.launcher_global_hotkey, spec);
        }
        if d.auto_preview_pane && !old.auto_preview_pane {
            self.sync_auto_preview()?;
        }
        if d.preview_text_size != old.preview_text_size {
            self.dirty_preview = true;
        }
        if d.preview_pretty != old.preview_pretty
            || d.preview_markdown != old.preview_markdown
            || d.pdf_internet_thumbs != old.pdf_internet_thumbs
        {
            self.preview_for = None;
            self.update_preview();
        }
        if d.view != old.view {
            self.set_view(d.view);
        }
        if d.hidden != old.hidden {
            self.reload(None);
            let msg = if d.hidden {
                "Showing hidden files"
            } else {
                "Hiding hidden files"
            };
            self.flash = Some(msg.to_owned());
        }
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.request_frame();
        if d.hidden != old.hidden && self.scene.split {
            self.focus_other()?;
            self.reload(None);
            self.focus_other()?;
        }
        self.refresh_other_pane()
    }
}
