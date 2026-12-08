//! Coordinator for Việc 2 features: Group by layout, Thumbnail size slider, Action bar,
//! background folder size orchestration, and Miller column view sync.

use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, Sender};

use super::*;
use crate::actionbar::{Action, ActionBarState, ACTIONS};
use crate::grid::{MAX_THUMB_DIP, MIN_THUMB_DIP};
use crate::group_view::GroupLayout;
use luna_core::clipboard;
use luna_core::group::{local_today_start_filetime, GroupBy};

pub(super) struct View2State {
    pub group_by: GroupBy,
    pub collapsed: HashSet<String>,
    pub groups: Option<GroupLayout>,
    pub dirsize: dirsize_ctl::DirSizeState,
    pub tags: tag_ctl::TagState,
    pub miller: miller_ctl::MillerState,
    pub index: index_ctl::IndexState,
    pub freq: luna_core::launcher_freq::FreqMap,
    pub launcher_prefs: luna_core::launcher_prefs::LauncherPrefs,
    pub pages: luna_core::sidebar_pages::SidebarPages,
    pub git: git_ctl::GitState,
    pub drive: drive_ctl::DriveCtlState,
    pub confirm: Option<confirm_ctl::ConfirmDialog>,
    pub conflict: Option<conflict_ctl::ConflictModal>,
    pub prompt: Option<text_prompt::TextPrompt>,
    pub conflict_tx: Sender<conflict_ctl::ConflictRequest>,
    pub conflict_rx: Receiver<conflict_ctl::ConflictRequest>,
    pub reason_tx: Sender<(String, luna_core::folder_error::FolderAccessReason)>,
    pub reason_rx: Receiver<(String, luna_core::folder_error::FolderAccessReason)>,
    pub folder_reason: Option<(String, luna_core::folder_error::FolderAccessReason)>,
    pub folder_err_hits: Vec<(luna_render::RectF, folder_err_view::FolderErrAction)>,
    pub folder_err_hot: Option<folder_err_view::FolderErrAction>,
    pub drive_hits: Vec<(luna_render::RectF, preview_drive_view::DriveAction)>,
    pub drive_hot: Option<preview_drive_view::DriveAction>,
    pub split_drag: bool,
    pub action_hot: Option<Action>,
    pub filter_hot: bool,
    pub filter: Option<crate::filter_ui::FilterPopup>,
    pub tasks_hot: bool,
    pub tasks: tasks_ctl::TasksState,
    pub ext: luna_core::extensions::ExtRegistry,
    pub active_tool: Option<tool_ctl::ActiveTool>,
    pub dup_tx: Sender<(Vec<luna_core::dup_finder::DupGroup>, bool)>,
    pub dup_rx: Receiver<(Vec<luna_core::dup_finder::DupGroup>, bool)>,
    pub search_field: crate::textfield::TextField,
    pub group_hot: bool,
    pub slider_hot: bool,
    pub slider_drag: bool,
    pub bench: super::bench_ctl::BenchState,
    pub gpu_health: super::gpu_ctl::GpuHealthState,
}

impl View2State {
    pub fn new(legacy_pins: &[String]) -> Self {
        let (conflict_tx, conflict_rx) = channel();
        let (reason_tx, reason_rx) = channel();
        let (dup_tx, dup_rx) = channel();
        let launcher_prefs = luna_core::launcher_prefs::LauncherPrefs::default_path()
            .map(|p| luna_core::launcher_prefs::LauncherPrefs::load(&p))
            .unwrap_or_default();
        let pages = luna_core::sidebar_pages::SidebarPages::default_path()
            .map(|p| luna_core::sidebar_pages::SidebarPages::load(&p, legacy_pins))
            .unwrap_or_else(|| {
                luna_core::sidebar_pages::SidebarPages::with_default_pins(legacy_pins.to_vec())
            });
        Self {
            group_by: GroupBy::None,
            collapsed: HashSet::new(),
            groups: None,
            dirsize: dirsize_ctl::DirSizeState::load_default(),
            tags: tag_ctl::TagState::load(),
            miller: miller_ctl::MillerState::default(),
            index: index_ctl::IndexState::default(),
            freq: luna_core::launcher_freq::default_path()
                .map(|p| luna_core::launcher_freq::FreqMap::load(&p))
                .unwrap_or_default(),
            launcher_prefs,
            pages,
            git: git_ctl::GitState::load(),
            drive: drive_ctl::DriveCtlState::new(),
            confirm: None,
            conflict: None,
            prompt: None,
            conflict_tx,
            conflict_rx,
            reason_tx,
            reason_rx,
            folder_reason: None,
            folder_err_hits: Vec::new(),
            folder_err_hot: None,
            drive_hits: Vec::new(),
            drive_hot: None,
            split_drag: false,
            action_hot: None,
            filter_hot: false,
            filter: None,
            tasks_hot: false,
            tasks: tasks_ctl::TasksState::default(),
            ext: luna_core::extensions::ExtRegistry::load_default(),
            active_tool: None,
            dup_tx,
            dup_rx,
            search_field: crate::textfield::TextField::new(""),
            group_hot: false,
            slider_hot: false,
            slider_drag: false,
            bench: super::bench_ctl::BenchState::default(),
            gpu_health: super::gpu_ctl::GpuHealthState::default(),
        }
    }

    pub fn save_launcher_prefs(&self) {
        if let Some(p) = luna_core::launcher_prefs::LauncherPrefs::default_path() {
            let _ = self.launcher_prefs.save(&p);
        }
    }

    pub fn save_pages(&self) {
        if let Some(p) = luna_core::sidebar_pages::SidebarPages::default_path() {
            let _ = self.pages.save(&p);
        }
    }

    pub(super) fn active_groups(
        &self,
        view: crate::layout::View,
        special_dir: bool,
        searching: bool,
    ) -> Option<&GroupLayout> {
        if view == crate::layout::View::Columns
            || special_dir
            || (!searching && self.group_by == GroupBy::None)
        {
            None
        } else {
            self.groups.as_ref()
        }
    }
}

impl App {
    pub(super) fn active_groups(&self) -> Option<&GroupLayout> {
        self.view2.active_groups(
            self.view,
            self.is_home() || self.is_recycle(),
            self.model.searching.is_some(),
        )
    }

    pub(super) fn rebuild_groups(&mut self) {
        if self.view == crate::layout::View::Columns || self.is_home() || self.is_recycle() {
            self.view2.groups = None;
            return;
        }
        let cols = (self.view == crate::layout::View::Grid).then(|| self.grid().cols);
        if let Some(q) = &self.model.searching {
            if let Ok(parsed) = luna_core::search_query::SearchQuery::parse(q) {
                self.view2.groups = Some(crate::group_view::build_search(
                    &self.model.entries,
                    &parsed,
                    &self.view2.collapsed,
                    cols,
                ));
                return;
            }
        }
        if self.view2.group_by == GroupBy::None {
            self.view2.groups = None;
            return;
        }
        self.view2.groups = Some(crate::group_view::build(
            &self.model.entries,
            self.view2.group_by,
            &self.view2.collapsed,
            cols,
            local_today_start_filetime(),
        ));
    }

    pub(super) fn cycle_group_by(&mut self) -> Result<()> {
        self.view2.group_by = self.view2.group_by.next();
        self.view2.collapsed.clear();
        if crate::display::opts().per_folder_sort
            && !self.is_home()
            && !self.is_recycle()
            && !self.is_tag_view()
        {
            self.folder_prefs.set_sort_group(
                &self.model.path,
                self.model.sort,
                self.model.descending,
                self.view2.group_by,
            );
            self.folder_prefs.save_default();
        }
        self.rebuild_groups();
        self.vp.row_h = self.row_height();
        self.vp.count = self.virtual_rows();
        self.vp.jump_to(0.0);
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    pub(super) fn toggle_group_header(&mut self, key: &str) -> Result<()> {
        if !self.view2.collapsed.remove(key) {
            self.view2.collapsed.insert(key.to_owned());
        }
        self.rebuild_groups();
        self.vp.count = self.virtual_rows();
        self.vp.reclamp();
        self.dirty_list = true;
        self.request_frame_ok()
    }

    pub(super) fn set_thumb_size(&mut self, px: u16, save: bool) -> Result<()> {
        let clamped = px.clamp(MIN_THUMB_DIP, MAX_THUMB_DIP);
        let mut d = crate::display::opts();
        if d.thumb_size != clamped {
            d.thumb_size = clamped;
            crate::display::set(d);
            self.rebuild_groups();
            self.vp.row_h = self.row_height();
            self.vp.count = self.virtual_rows();
            self.vp.reclamp();
            self.dirty_list = true;
            self.dirty_status = true;
        }
        if save {
            if let Err(e) = self.prefs.update(|s| d.store(s)) {
                self.flash = Some(format!("Couldn't save settings: {}", e.message()));
                self.dirty_status = true;
            }
        }
        self.request_frame_ok()
    }

    pub(super) fn slider_size_at(&self, lx: f32) -> u16 {
        let (a, b) = crate::layout::thumb_slider_x(self.scene.content_w() as f32, self.scene.scale);
        let t = ((lx - a) / (b - a).max(1.0)).clamp(0.0, 1.0);
        (f32::from(MIN_THUMB_DIP) + t * f32::from(MAX_THUMB_DIP - MIN_THUMB_DIP)).round() as u16
    }

    pub(super) fn after_entries_ready(&mut self) {
        self.rebuild_groups();
        self.view2
            .tags
            .sync_folder(&self.model.path, &self.model.entries);
        self.model.tag_ranks = self.view2.tags.ranks_in_dir(&self.model.path);
        if self.model.sort == luna_core::sort::SortKey::Tag {
            self.model.resort();
        }
        self.probe_folder_error_if_failed();
        self.sync_git_for_current_dir(false);
        if crate::display::opts().dir_sizes
            && !luna_core::shell_ns::is_shell_ns(&self.model.path)
            && !self.is_mtp_view()
        {
            self.view2
                .dirsize
                .schedule(&self.model.path, &self.model.entries, self.hwnd);
        } else {
            self.view2.dirsize.cancel_and_clear_current();
        }
        if self.is_columns_view() && self.view2.miller.cols.is_empty() {
            self.sync_miller_to_current();
        }
    }

    pub(super) fn on_dirsize(&mut self) -> Result<()> {
        let names = self.view2.dirsize.drain();
        if names.is_empty() || self.view != crate::layout::View::Details || self.is_recycle() {
            return Ok(());
        }
        self.view2.dirsize.save_default();
        let rows: Vec<usize> = self
            .model
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_dir && names.contains(&e.name.to_lowercase()))
            .map(|(i, _)| i)
            .collect();
        if !rows.is_empty() {
            self.queue_row_repaint(&rows);
        }
        Ok(())
    }

    pub(super) fn entry_full_path(&self, index: usize) -> Option<String> {
        if self.is_tag_view() {
            return self.view2.tags.virtual_paths.get(index).cloned();
        }
        let e = self.model.entries.get(index)?;
        if let Some(t) = self.model.targets.get(&e.name) {
            return Some(t.clone());
        }
        Some(e.full_path(&self.model.path))
    }

    pub(super) fn action_target_paths(&self) -> Vec<String> {
        if self.is_columns_view() {
            return self
                .miller_preview_target()
                .map(|(_, p)| vec![p])
                .unwrap_or_default();
        }
        if self.is_tag_view() {
            let mut idx = self.sel.indices();
            if idx.is_empty() {
                idx.extend(self.sel.focus);
            }
            return idx
                .into_iter()
                .filter_map(|i| self.view2.tags.virtual_paths.get(i).cloned())
                .collect();
        }
        self.selected_paths()
    }

    pub(super) fn actionbar_state(&self) -> ActionBarState {
        let visible = !self.is_home();
        let has_sel = !self.action_target_paths().is_empty();
        let fs_dir = visible && !self.is_recycle() && !self.is_tag_view();
        let can_paste = fs_dir && clipboard::get_files(self.hwnd).is_some();
        let single_fs = fs_dir && self.sel.single().or(self.sel.focus).is_some();
        let enabled = ACTIONS.map(|a| match a {
            Action::Cut | Action::Copy | Action::Share => has_sel && fs_dir,
            Action::Paste => can_paste,
            Action::Rename => single_fs,
            Action::Delete => has_sel && visible && !self.is_tag_view(),
            Action::Tag => has_sel && visible && !self.is_recycle(),
        });
        ActionBarState {
            enabled,
            hot: self.view2.action_hot,
            visible,
            show_filter: visible,
            filter_count: self.model.facet_filter().count(),
            filter_open: self.view2.filter.is_some(),
            filter_hot: self.view2.filter_hot,
        }
    }

    pub(super) fn on_action(&mut self, act: Action) -> Result<()> {
        let st = self.actionbar_state();
        if !st.visible || !st.enabled[act.idx()] {
            return Ok(());
        }
        let s = self.scene.scale;
        match act {
            Action::Cut => self.copy_selected(true),
            Action::Copy => self.copy_selected(false),
            Action::Paste => self.paste(),
            Action::Rename => return self.start_rename(),
            Action::Delete => self.delete_selected(false),
            Action::Share => {
                let names = self.selected_names();
                self.file_command(crate::ctxmenu::Act::Share, &names);
            }
            Action::Tag => {
                let slots = crate::actionbar::layout(self.scene.list_w() as f32, s);
                let ax = self.scene.list_x() as f32 + slots[Action::Tag.idx()].1;
                let ay =
                    (self.scene.content_top() as f32 + crate::layout::ACTIONBAR_DIP * s).round();
                return self.open_tag_picker(ax, ay);
            }
        }
        self.request_frame_ok()
    }
}
