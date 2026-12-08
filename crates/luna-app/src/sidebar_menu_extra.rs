//! Task 12 custom context menus & command dispatch (sidebar pages, Launcher items,
//! Terminal profiles, TortoiseGit actions, and tag merging).

use super::{
    LCH_HIDE, LCH_PIN, QA_ADD_PAGE, QA_DEL_PAGE, QA_MOVE_LEFT, QA_MOVE_RIGHT, QA_RENAME_PAGE,
};
use crate::app::ctxmenu_ctl::CustomAction;
use crate::app::App;
use crate::popup_menu::CustomItem;
use windows::core::Result;
use windows::Win32::Foundation::POINT;

impl App {
    pub(in crate::app) fn quick_access_menu(&mut self, at: POINT) -> Result<()> {
        let idx = self.view2.pages.active;
        let total = self.view2.pages.pages.len();
        let items = vec![
            Some(CustomItem::action(
                QA_ADD_PAGE,
                "New sidebar page\u{2026}",
                "\u{E710}",
            )),
            Some(CustomItem::action(
                QA_RENAME_PAGE,
                "Rename page\u{2026}",
                "\u{E70F}",
            )),
            Some(
                CustomItem::action(QA_MOVE_LEFT, "Move page left", "\u{E76B}")
                    .with_enabled(idx > 0),
            ),
            Some(
                CustomItem::action(QA_MOVE_RIGHT, "Move page right", "\u{E76C}")
                    .with_enabled(idx + 1 < total),
            ),
            None,
            Some(
                CustomItem::danger(QA_DEL_PAGE, "Delete page", "\u{E74D}").with_enabled(total > 1),
            ),
        ];
        self.open_custom_menu(at, items, CustomAction::QuickAccessHeading)
    }

    pub(in crate::app) fn launcher_item_menu(&mut self, path: String, at: POINT) -> Result<()> {
        let pinned = self.view2.launcher_prefs.is_pinned(&path);
        let items = vec![
            Some(CustomItem::action(
                LCH_PIN,
                if pinned {
                    "Unpin from top"
                } else {
                    "Pin to top"
                },
                "\u{E718}",
            )),
            Some(CustomItem::danger(
                LCH_HIDE,
                "Hide from results",
                "\u{ED1A}",
            )),
        ];
        self.open_custom_menu(at, items, CustomAction::LauncherItem { path })
    }

    pub(super) fn dispatch_extra_action(&mut self, action: CustomAction, id: u32) -> Result<()> {
        match action {
            CustomAction::QuickAccessHeading => {
                let idx = self.view2.pages.active;
                match id {
                    QA_ADD_PAGE => self.open_text_prompt(
                        "New sidebar page",
                        "Work",
                        crate::app::text_prompt::PromptKind::AddSidebarPage,
                    ),
                    QA_RENAME_PAGE => {
                        let cur_name = self.view2.pages.active_page().name.clone();
                        self.open_text_prompt(
                            "Rename sidebar page",
                            &cur_name,
                            crate::app::text_prompt::PromptKind::RenameSidebarPage(idx),
                        );
                    }
                    QA_MOVE_LEFT | QA_MOVE_RIGHT => {
                        let delta = if id == QA_MOVE_LEFT { -1 } else { 1 };
                        if self.view2.pages.move_page(idx, delta) {
                            self.view2.save_pages();
                            self.rebuild_sidebar();
                        }
                    }
                    QA_DEL_PAGE => {
                        if self.view2.pages.delete_page(idx) {
                            self.view2.save_pages();
                            self.apply_active_sidebar_page();
                        }
                    }
                    _ => {}
                }
            }
            CustomAction::SidebarDrive { root, kind } => self.on_drive_menu(root, kind, id)?,
            CustomAction::TerminalMenu { dir } => {
                let profiles = luna_core::terminal::discover_profiles();
                let admin = id == 999;
                let profile = if admin {
                    None
                } else {
                    profiles.get(id.saturating_sub(1) as usize)
                };
                if let Err(e) = luna_core::terminal::launch_profile(self.hwnd, profile, &dir, admin)
                {
                    self.flash = Some(e.to_string());
                    self.dirty_status = true;
                }
            }
            CustomAction::TortoiseGit { target } => {
                if let (Some(exe), Some(&cmd)) = (
                    luna_core::tortoise_git::detect_exe(),
                    luna_core::tortoise_git::ALL_TORTOISE_CMDS.get(id.saturating_sub(1) as usize),
                ) {
                    let _ = luna_core::tortoise_git::launch(&exe, cmd, &target);
                }
            }
            CustomAction::PinToPage { path } => {
                let idx = id.saturating_sub(1) as usize;
                if self.view2.pages.pin_to(idx, &path) {
                    self.view2.save_pages();
                    if idx == self.view2.pages.active {
                        self.apply_active_sidebar_page();
                    }
                    self.flash = Some(crate::i18n::ts("Pinned to page").to_owned());
                    self.dirty_status = true;
                }
            }
            CustomAction::MergeTag { source_id } => {
                if let Some(dst) = self
                    .view2
                    .tags
                    .store
                    .defs()
                    .get(id.saturating_sub(1) as usize)
                    .map(|d| d.id.clone())
                {
                    self.view2.tags.store.merge_tags(&source_id, &dst);
                    let _ = self.view2.tags.save();
                    self.refresh_after_tag_change();
                }
            }
            CustomAction::LauncherItem { path } => {
                match id {
                    LCH_PIN => {
                        self.view2.launcher_prefs.toggle_pin(&path);
                    }
                    LCH_HIDE => {
                        self.view2.launcher_prefs.hide(&path);
                    }
                    _ => {}
                }
                self.view2.save_launcher_prefs();
                self.launcher_changed()?;
            }
            CustomAction::Columns
            | CustomAction::SearchScope
            | CustomAction::SidebarRecycle { .. }
            | CustomAction::SidebarNetwork
            | CustomAction::SidebarHome { .. }
            | CustomAction::SidebarTag { .. }
            | CustomAction::SidebarFolder { .. }
            | CustomAction::SidebarPin { .. }
            | CustomAction::SidebarFavorite { .. }
            | CustomAction::TagsHeading { .. } => {}
        }
        Ok(())
    }
}
