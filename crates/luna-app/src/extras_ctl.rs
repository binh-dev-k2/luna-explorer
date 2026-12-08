//! Luna's own commands next to the shell's: items on top of the context menu (pin, terminal,
//! copy name), Alt+Enter for Properties and Ctrl+` for a terminal.

use super::*;
use crate::i18n::ts;
use luna_core::{clipboard, shellmenu};
use luna_ui::host::{set_msg_hook, MsgHook};

/// Context-menu item ids (below the shell's range).
pub(super) const PIN_CMD: u32 = 1;
const TERMINAL_CMD: u32 = 2;
pub(super) const COPY_NAME_CMD: u32 = 3;

impl App {
    /// Folder a terminal opens in for a menu on `names`: one selected folder, or the open folder.
    pub(super) fn terminal_target_for(&self, names: &[String]) -> Option<String> {
        self.terminal_target(names)
    }

    fn terminal_target(&self, names: &[String]) -> Option<String> {
        if self.is_recycle() {
            return None;
        }
        match names {
            [] if !self.is_home() => Some(self.model.path.clone()),
            [one] => {
                let e = self.model.entries.iter().find(|e| &e.name == one)?;
                e.is_dir.then(|| path::join(&self.model.path, one))
            }
            _ => None,
        }
    }

    /// Our items on top of the shell menu.
    pub(super) fn menu_extras(&self, names: &[String]) -> Vec<(u32, &'static str)> {
        let mut items = self.pin_menu_items(names);
        if crate::display::opts().menu_quick_actions {
            if self.terminal_target(names).is_some() {
                items.push((TERMINAL_CMD, ts("Open in Terminal")));
            }
            if !names.is_empty() {
                items.push((COPY_NAME_CMD, ts("Copy name")));
            }
        }
        items
    }

    pub(super) fn on_menu_extra(&mut self, id: u32, names: &[String]) {
        match id {
            PIN_CMD => self.on_pin_menu(id, names),
            TERMINAL_CMD => {
                if let Some(dir) = self.terminal_target(names) {
                    self.open_terminal(&dir);
                }
            }
            COPY_NAME_CMD => {
                // Names only, one per line (search results keep their relative folder).
                let text = names.join("\r\n");
                self.flash = Some(match clipboard::set_text(self.hwnd, &text) {
                    Ok(()) => ts("Copied").to_owned(),
                    Err(e) => e.to_string(),
                });
                self.dirty_status = true;
            }
            _ => {}
        }
    }

    /// Ctrl+`: a terminal in the open folder (or the selected folder).
    pub(super) fn terminal_here(&mut self) -> Result<()> {
        let names = self.selected_names();
        let target = self
            .terminal_target(&names)
            .or_else(|| self.terminal_target(&[]));
        if let Some(dir) = target {
            self.open_terminal(&dir);
        }
        self.request_frame_ok()
    }

    /// Windows Terminal when installed, otherwise PowerShell, started in `dir`.
    fn open_terminal(&mut self, dir: &str) {
        if let Err(e) = luna_core::terminal::launch_profile(self.hwnd, None, dir, false) {
            self.flash = Some(format!("Couldn't open a terminal: {e}"));
            self.dirty_status = true;
        }
    }

    pub(super) fn open_terminal_menu(&mut self, names: &[String], at: POINT) -> Result<()> {
        let Some(dir) = self
            .terminal_target(names)
            .or_else(|| self.terminal_target(&[]))
        else {
            return Ok(());
        };
        let profiles = luna_core::terminal::discover_profiles();
        let mut items: Vec<crate::popup_menu::CustomEntry> = profiles
            .iter()
            .enumerate()
            .map(|(i, p)| {
                Some(crate::popup_menu::CustomItem::action(
                    i as u32 + 1,
                    p.name.clone(),
                    "\u{E756}",
                ))
            })
            .collect();
        items.push(None);
        items.push(Some(crate::popup_menu::CustomItem::action(
            999,
            "Open Terminal here as administrator",
            "\u{E7EF}",
        )));
        self.open_custom_menu(
            at,
            items,
            crate::app::ctxmenu_ctl::CustomAction::TerminalMenu { dir },
        )
    }

    pub(super) fn run_extra_file_act(
        &mut self,
        act: crate::ctxmenu::Act,
        names: &[String],
        at: POINT,
    ) -> Result<()> {
        use crate::app::ctxmenu_ctl::CustomAction;
        use crate::ctxmenu::Act;
        let folder = names.len() == 1
            && self
                .model
                .entries
                .iter()
                .any(|e| e.name == names[0] && e.is_dir);
        let target = match names {
            [one] if folder => path::join(&self.model.path, one),
            _ => self.model.path.clone(),
        };
        match act {
            Act::OpenInOtherPane => {
                if let Some(full) = names.first().map(|n| path::join(&self.model.path, n)) {
                    let t = if folder {
                        full
                    } else {
                        path::parent(&full).unwrap_or(full)
                    };
                    self.open_in_other_pane(t)?;
                }
            }
            Act::PinToStart => {
                let res = luna_core::shellx::pin_to_start(self.hwnd, &self.model.path, names);
                if let Err(e) = res {
                    self.flash = Some(e.to_string());
                    self.dirty_status = true;
                }
            }
            Act::PinToPage => {
                let items: Vec<crate::popup_menu::CustomEntry> = self
                    .view2
                    .pages
                    .pages
                    .iter()
                    .enumerate()
                    .map(|(i, pg)| {
                        Some(crate::popup_menu::CustomItem::action(
                            i as u32 + 1,
                            pg.name.clone(),
                            "\u{E718}",
                        ))
                    })
                    .collect();
                return self.open_custom_menu(at, items, CustomAction::PinToPage { path: target });
            }
            Act::TortoiseGit => {
                let ttarget = match names {
                    [one] => path::join(&self.model.path, one),
                    _ => self.model.path.clone(),
                };
                let items: Vec<crate::popup_menu::CustomEntry> =
                    luna_core::tortoise_git::ALL_TORTOISE_CMDS
                        .iter()
                        .enumerate()
                        .map(|(i, cmd)| {
                            Some(crate::popup_menu::CustomItem::action(
                                i as u32 + 1,
                                cmd.label(),
                                "\u{E943}",
                            ))
                        })
                        .collect();
                return self.open_custom_menu(
                    at,
                    items,
                    CustomAction::TortoiseGit { target: ttarget },
                );
            }
            _ => {}
        }
        Ok(())
    }

    /// Open with, ZIP, Share and wallpaper from Luna's context menu.
    pub(super) fn file_command(&mut self, act: crate::ctxmenu::Act, names: &[String]) {
        use crate::ctxmenu::Act;
        use luna_core::shellx;
        if matches!(act, Act::Compress | Act::Extract) && self.guard_zip_writable() {
            self.request_frame();
            return;
        }
        let dir = self.model.path.clone();
        let first = names.first().map(|n| path::join(&dir, n));
        let result = match (act, first) {
            (Act::OpenWith, Some(p)) => shellx::open_with(self.hwnd, &p),
            (Act::RunAsAdmin, Some(p)) => {
                let wide = path::to_wide_z(&p);
                let dir_w = path::to_wide_z(&dir);
                // SAFETY: `wide`/`dir_w` are NUL-terminated; "runas" triggers standard UAC launch.
                unsafe {
                    ShellExecuteW(
                        Some(self.hwnd),
                        w!("runas"),
                        PCWSTR(wide.as_ptr()),
                        None,
                        PCWSTR(dir_w.as_ptr()),
                        SW_SHOWNORMAL,
                    );
                }
                Ok(())
            }
            (Act::Share, Some(_)) => shellx::share(self.hwnd, &dir, names),
            (Act::Wallpaper, Some(p)) => shellx::set_wallpaper(&p).map(|()| {
                self.flash = Some(ts("Desktop background changed").to_owned());
            }),
            (Act::Compress, Some(_)) => {
                self.compress_with_format(luna_core::archive::ArchiveFormat::Zip, names);
                Ok(())
            }
            (Act::Extract, Some(p)) => {
                self.launch_extract_archive(p, dir, None);
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(e) = result {
            self.flash = Some(e.to_string());
        }
        self.dirty_status = true;
    }

    /// Alt+Enter: the shell's Properties for the selection, or for the open folder.
    pub(super) fn show_properties(&mut self) -> Result<()> {
        if self.is_home() || self.is_recycle() {
            return Ok(());
        }
        let names = self.selected_names();
        let paths: Vec<String> = if names.is_empty() {
            vec![self.model.path.clone()]
        } else {
            names
                .iter()
                .map(|n| path::join(&self.model.path, n))
                .collect()
        };
        if let Err(e) = shellmenu::properties(self.hwnd, &paths) {
            self.flash = Some(e.to_string());
            self.dirty_status = true;
        }
        self.request_frame_ok()
    }

    /// Shows the native shell menu at screen point `at` for the selection, or the folder
    /// background when `on_items` is false. `extended` adds Shift-only verbs.
    pub(super) fn context_menu(&mut self, at: POINT, on_items: bool, extended: bool) {
        if self.is_home() || self.is_recycle() || !crate::display::opts().shell_extensions {
            return;
        }
        let names = if on_items {
            self.selected_names()
        } else {
            Vec::new()
        };
        let dir = self.model.path.clone();
        let extra = self.menu_extras(&names);
        let menu = if names.is_empty() {
            shellmenu::for_background(self.hwnd, &dir)
        } else {
            shellmenu::for_items(self.hwnd, &dir, &names)
        };
        let result = menu.and_then(|m| {
            shellmenu::show(self.hwnd, &m, at, extended, &extra, |active| {
                set_msg_hook(active.map(|m| {
                    let m = m.clone();
                    Box::new(move |msg, w, l| shellmenu::handle_menu_msg(&m, msg, w, l)) as MsgHook
                }))
            })
        });
        match result {
            Ok(out) => {
                match out.picked {
                    // Shell verbs (rename, delete, new, paste, …) may change the folder.
                    shellmenu::Picked::Shell => self.reload(None),
                    shellmenu::Picked::Extra(id) => self.on_menu_extra(id, &names),
                    shellmenu::Picked::Nothing => {}
                }
                if let Some(ms) = out.slow_query_ms {
                    self.flash = Some(format!(
                        "{} ({ms} ms)",
                        crate::i18n::ts("Slow shell menu extension")
                    ));
                    self.dirty_status = true;
                    self.dirty_chrome = true;
                }
            }
            Err(e) => {
                self.flash = Some(e.to_string());
                self.dirty_chrome = true;
            }
        }
    }

    pub(super) fn open_selected_in_new_tab(&mut self, names: &[String]) -> Result<()> {
        if let Some(full) =
            self.entry_full_path(self.sel.single().or(self.sel.focus).unwrap_or(usize::MAX))
        {
            let is_dir = self
                .sel
                .single()
                .or(self.sel.focus)
                .and_then(|i| self.model.entries.get(i))
                .is_some_and(|e| e.is_dir);
            let target = if is_dir {
                full
            } else {
                path::parent(&full).unwrap_or(full)
            };
            self.new_tab(target, false)?;
        } else if let Some(n) = names.first() {
            let target = path::join(&self.model.path, n);
            self.new_tab(target, false)?;
        }
        Ok(())
    }
}
