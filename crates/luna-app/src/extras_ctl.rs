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

/// `CREATE_NEW_CONSOLE`: a shell started from a GUI app gets its own window.
const CREATE_NEW_CONSOLE: u32 = 0x10;

impl App {
    /// Folder a terminal opens in for a menu on `names`: one selected folder, or the open folder.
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
        use std::os::windows::process::CommandExt;
        let wt = std::process::Command::new("wt.exe")
            .arg("-d")
            .arg(dir)
            .spawn();
        if wt.is_ok() {
            return;
        }
        let ps = std::process::Command::new("powershell.exe")
            .arg("-NoExit")
            .current_dir(dir)
            .creation_flags(CREATE_NEW_CONSOLE)
            .spawn();
        if let Err(e) = ps {
            self.flash = Some(format!("Couldn't open a terminal: {e}"));
            self.dirty_status = true;
        }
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
                self.flash = Some(ts("Compressing\u{2026}").to_owned());
                let dir = dir.clone();
                let names = names.to_vec();
                self.run_archive("compress", move || {
                    let stem = luna_core::archive::archive_stem(&dir, &names);
                    let zip = luna_core::archive::free_name(&dir, &stem, "zip");
                    let path = luna_core::archive::compress(&dir, &names, &zip)?;
                    Ok((path, zip))
                });
                Ok(())
            }
            (Act::Extract, Some(p)) => {
                self.flash = Some(ts("Extracting\u{2026}").to_owned());
                self.run_archive("extract", move || {
                    let folder = luna_core::archive::extract(&p)?;
                    let name = folder.rsplit('\\').next().unwrap_or("").to_owned();
                    Ok((folder, name))
                });
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(e) = result {
            self.flash = Some(e.to_string());
        }
        self.dirty_status = true;
    }

    fn run_archive<F>(&self, label: &'static str, work: F)
    where
        F: FnOnce() -> std::result::Result<(String, String), luna_core::CoreError> + Send + 'static,
    {
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let msg = match work() {
                Ok((path, select)) => {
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
                Err(e) => OpResult::Normal {
                    label: None,
                    result: Err(e),
                    stamps: Vec::new(),
                    select: None,
                    start_rename: None,
                },
            };
            // A closed receiver only means the window is gone.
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
}
