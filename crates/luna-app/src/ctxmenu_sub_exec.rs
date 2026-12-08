//! Execution of primary file context menu actions and cascaded submenu commands.

use super::SubAct;
use crate::app::*;
use crate::ctxmenu::Act;
use crate::i18n::ts;
use luna_core::archive::ArchiveFormat;
use luna_core::clipboard;

impl App {
    pub(in crate::app) fn run_file_act(
        &mut self,
        act: Act,
        names: &[String],
        at: POINT,
        on_items: bool,
    ) -> Result<()> {
        match act {
            Act::Open => self.open_selected(),
            Act::OpenWith
            | Act::RunAsAdmin
            | Act::Compress
            | Act::Extract
            | Act::Share
            | Act::Wallpaper => {
                self.file_command(act, names);
            }
            Act::OpenNewTab => self.open_selected_in_new_tab(names)?,
            Act::OpenContaining => self.open_containing_selected(),
            Act::HideResult => self.hide_selected_results(),
            Act::CopyAllPaths => self.copy_search_paths(),
            Act::ExportResults => self.export_search_results(),
            Act::Terminal => self.open_terminal_menu(names, at)?,
            Act::OpenInOtherPane | Act::PinToPage | Act::PinToStart | Act::TortoiseGit => {
                self.run_extra_file_act(act, names, at)?
            }
            Act::Cut => self.copy_selected(true),
            Act::Copy => self.copy_selected(false),
            Act::Paste => self.paste(),
            Act::Rename => self.start_rename()?,
            Act::Delete => self.delete_selected(false),
            Act::Restore => self.restore_recycle_selected(),
            Act::DeletePermanent => self.delete_recycle_selected(),
            Act::EmptyRecycleBin => self.empty_recycle_bin(),
            Act::CopyPath if names.is_empty() => {
                let text = self.model.path.clone();
                self.flash = Some(match clipboard::set_text(self.hwnd, &text) {
                    Ok(()) => "Path copied".to_owned(),
                    Err(e) => e.to_string(),
                });
            }
            Act::CopyPath => self.copy_paths(),
            Act::CopyName => self.on_menu_extra(extras_ctl::COPY_NAME_CMD, names),
            Act::Pin | Act::Unpin => self.on_menu_extra(extras_ctl::PIN_CMD, names),
            Act::AddToBookmarks | Act::AddToTags | Act::Extensions => {}
            Act::Favorite | Act::Unfavorite => {
                let t = match names {
                    [one] => path::join(&self.model.path, one),
                    _ => self.model.path.clone(),
                };
                self.toggle_favorite(&t);
            }
            Act::NewFolder => self.create_folder(),
            Act::NewFile => self.create_file(),
            Act::NewFolderWithSelection => self.create_folder_with_selection(),
            Act::Refresh => self.press(Button::Refresh),
            Act::Properties => self.show_properties()?,
            Act::More => self.context_menu(at, on_items, false),
        }
        Ok(())
    }

    pub(super) fn exec_file_sub(&mut self, act: &SubAct, names: &[String]) -> Result<()> {
        match act {
            SubAct::Compress(fmt) => self.compress_with_format(*fmt, names),
            SubAct::ToggleFavorite => {
                let t = match names {
                    [one] => path::join(&self.model.path, one),
                    _ => self.model.path.clone(),
                };
                self.toggle_favorite(&t);
            }
            SubAct::PinSidebar => self.on_menu_extra(extras_ctl::PIN_CMD, names),
            SubAct::PinToPage(pg_idx) => {
                let t = match names {
                    [one]
                        if self
                            .model
                            .entries
                            .iter()
                            .any(|e| &e.name == one && e.is_dir) =>
                    {
                        path::join(&self.model.path, one)
                    }
                    _ => self.model.path.clone(),
                };
                self.pin_path_to_page(t, *pg_idx);
            }
            SubAct::ToggleTag(tag_id) => {
                let targets = self.sub_target_paths(names);
                let all_have = !targets.is_empty()
                    && targets.iter().all(|p| self.view2.tags.store.has(p, tag_id));
                for p in &targets {
                    if all_have || !self.view2.tags.store.has(p, tag_id) {
                        self.view2.tags.store.toggle(p, tag_id);
                    }
                }
                if let Err(e) = self.view2.tags.save() {
                    self.flash = Some(e.to_string());
                    self.dirty_status = true;
                }
                self.refresh_after_tag_change();
            }
            SubAct::NewTag => {
                let targets = self.sub_target_paths(names);
                return self.open_tag_creator(
                    180.0 * self.scene.scale,
                    140.0 * self.scene.scale,
                    targets,
                );
            }
            SubAct::Terminal(idx) => {
                let dir = self.terminal_target_for(names);
                if let Some((dir, prof)) =
                    dir.zip(luna_core::terminal::discover_profiles().get(*idx))
                {
                    let _ = luna_core::terminal::launch_profile(self.hwnd, Some(prof), &dir, false);
                }
            }
            SubAct::TerminalAdmin => {
                if let Some(dir) = self.terminal_target_for(names) {
                    let _ = luna_core::terminal::launch_profile(self.hwnd, None, &dir, true);
                }
            }
            SubAct::Tortoise(idx) => {
                let t = match names {
                    [one] => path::join(&self.model.path, one),
                    _ => self.model.path.clone(),
                };
                if let (Some(exe), Some(cmd)) = (
                    luna_core::tortoise_git::detect_exe(),
                    luna_core::tortoise_git::ALL_TORTOISE_CMDS.get(*idx),
                ) {
                    let _ = luna_core::tortoise_git::launch(&exe, *cmd, &t);
                }
            }
            SubAct::ExtTool(id) => self.launch_ext_tool(id, names)?,
        }
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    pub(in crate::app) fn compress_with_format(&mut self, fmt: ArchiveFormat, names: &[String]) {
        if self.guard_zip_writable() || names.is_empty() {
            self.request_frame();
            return;
        }
        let dir = self.model.path.clone();
        let names = names.to_vec();
        let stem = luna_core::archive::archive_stem(&dir, &names);
        let out_name = luna_core::archive::free_name(&dir, &stem, fmt.ext());
        let to_path = path::join(&dir, &out_name);
        let title = format!("Compress to {}: {out_name}", fmt.ext().to_ascii_uppercase());
        self.flash = Some(ts("Compressing\u{2026}").to_owned());
        self.dirty_status = true;
        let srcs: Vec<String> = names.iter().map(|n| path::join(&dir, n)).collect();
        self.run_archive_job(
            "compress",
            luna_core::task_ops::TaskKind::Compress,
            title,
            srcs,
            to_path,
            move || {
                let path = luna_core::archive::compress_with(&dir, &names, &out_name, fmt)?;
                Ok((path, out_name))
            },
        );
    }

    fn pin_path_to_page(&mut self, target: String, page_idx: usize) {
        if let Some(pg) = self.view2.pages.pages.get_mut(page_idx) {
            if !pg.pins.iter().any(|p| p.eq_ignore_ascii_case(&target)) {
                pg.pins.push(target);
                self.view2.save_pages();
                self.rebuild_sidebar();
                self.dirty_chrome = true;
            }
            self.flash = Some(ts("Pinned to page").to_owned());
            self.dirty_status = true;
        }
    }

    pub(in crate::app) fn launch_ext_tool(&mut self, id: &str, names: &[String]) -> Result<()> {
        self.open_ext_tool(id, names)
    }

    pub(in crate::app) fn run_archive_job<F>(
        &mut self,
        label: &'static str,
        kind: luna_core::task_ops::TaskKind,
        title: String,
        sources: Vec<String>,
        to_path: String,
        work: F,
    ) where
        F: FnOnce() -> std::result::Result<(String, String), luna_core::CoreError> + Send + 'static,
    {
        let from_path = sources.first().cloned().unwrap_or_default();
        let (_ctrl, reporter) =
            self.start_managed_task(kind, title, from_path, to_path, 0, sources.len().max(1));
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let (est_bytes, est_items) = luna_core::task_ops::estimate_tree(&sources);
            reporter.progress(0, est_bytes, 0, est_items);
            let msg = match work() {
                Ok((path, select)) => {
                    reporter.finish(
                        luna_core::task_ops::TaskState::Completed,
                        Some(est_bytes),
                        Some(est_items),
                    );
                    let changes = vec![luna_core::ops_track::Change::Created { path }];
                    let stamps = luna_core::ops::capture_stamps(&changes);
                    OpResult::Normal {
                        label: Some(label),
                        result: Ok((luna_core::ops::OpOutcome::Done, changes)),
                        stamps,
                        select: Some(select),
                        start_rename: None,
                    }
                }
                Err(e) => {
                    reporter.finish(
                        luna_core::task_ops::TaskState::Failed(e.to_string()),
                        None,
                        None,
                    );
                    OpResult::Normal {
                        label: None,
                        result: Err(e),
                        stamps: Vec::new(),
                        select: None,
                        start_rename: None,
                    }
                }
            };
            let _ = tx.send(msg);
            // SAFETY: Posting to our own window from the archive worker.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_OPDONE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }

    pub(in crate::app) fn launch_extract_archive(
        &mut self,
        p: String,
        dir: String,
        password: Option<String>,
    ) {
        let archive_name = std::path::Path::new(&p)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.flash = Some(ts("Extracting\u{2026}").to_owned());
        let (_ctrl, reporter) = self.start_managed_task(
            luna_core::task_ops::TaskKind::Extract,
            format!("Extract: {archive_name}"),
            p.clone(),
            dir.clone(),
            0,
            1,
        );
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let (est_bytes, est_items) =
                luna_core::task_ops::estimate_tree(std::slice::from_ref(&p));
            reporter.progress(0, est_bytes, 0, est_items);
            let msg = match luna_core::archive::extract_with_password(&p, password.as_deref()) {
                Ok(folder) => {
                    reporter.finish(
                        luna_core::task_ops::TaskState::Completed,
                        Some(est_bytes),
                        Some(est_items),
                    );
                    let select = folder.rsplit('\\').next().unwrap_or("").to_owned();
                    let changes = vec![luna_core::ops_track::Change::Created { path: folder }];
                    let stamps = luna_core::ops::capture_stamps(&changes);
                    crate::app::actions::OpResult::Normal {
                        label: Some("extract"),
                        result: Ok((luna_core::ops::OpOutcome::Done, changes)),
                        stamps,
                        select: Some(select),
                        start_rename: None,
                    }
                }
                Err(e) => {
                    let err_str = e.to_string();
                    if luna_core::archive::is_password_error(&err_str) {
                        let reason = if password.is_some() {
                            ts("Incorrect password")
                        } else {
                            ts("Password required")
                        };
                        reporter.finish(
                            luna_core::task_ops::TaskState::Failed(reason.to_owned()),
                            None,
                            None,
                        );
                        crate::app::actions::OpResult::NeedArchivePassword(
                            crate::app::text_prompt::ArchiveRetry::Extract { path: p, dir },
                        )
                    } else {
                        reporter.finish(
                            luna_core::task_ops::TaskState::Failed(err_str),
                            None,
                            None,
                        );
                        crate::app::actions::OpResult::Normal {
                            label: None,
                            result: Err(e),
                            stamps: Vec::new(),
                            select: None,
                            start_rename: None,
                        }
                    }
                }
            };
            let _ = tx.send(msg);
            // SAFETY: Wakes UI thread via WM_OPDONE so folder refreshes or prompts for password.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_OPDONE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }
}
