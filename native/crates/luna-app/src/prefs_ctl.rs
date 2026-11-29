//! Persisted preferences (pinned folders, columns) and the sidebar pin commands.

use super::*;
use crate::columns::{self, ColCfg};
use luna_core::popup::{popup, Item};
use luna_core::settings::{self, Settings};

/// Shell-menu item id for "Pin to sidebar" / "Unpin from sidebar".
const PIN_CMD: u32 = 1;
const UNPIN: u32 = 1;
const MOVE_UP: u32 = 2;
const MOVE_DOWN: u32 = 3;
const NEW_TAB: u32 = 4;

pub(super) struct Prefs {
    path: Option<std::path::PathBuf>,
    pub pins: Vec<String>,
    /// Paths typed into the address bar, newest first.
    pub typed: Vec<String>,
}

impl Prefs {
    /// Reads the settings file and applies the column setup.
    pub fn load() -> Self {
        let path = settings::default_path();
        let s = path.as_deref().map(Settings::load).unwrap_or_default();
        columns::set_cfg(ColCfg::load(&s));
        super::settings_ctl::apply_loaded(crate::display::Display::load(&s));
        Self {
            path,
            pins: s.all("pin"),
            typed: s.all("typed"),
        }
    }

    /// Re-reads the file (another window may have saved), applies `f` and writes it back.
    pub fn update(&mut self, f: impl FnOnce(&mut Settings)) -> Result<()> {
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        let mut s = Settings::load(&path);
        f(&mut s);
        self.pins = s.all("pin");
        self.typed = s.all("typed");
        s.save(&path).map_err(|e| {
            windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string())
        })
    }
}

/// Typed paths remembered for suggestions.
const TYPED_MAX: usize = 15;

/// `list` with `path` moved to the front (case-insensitive), capped.
pub(super) fn remember(list: &[String], path: &str) -> Vec<String> {
    std::iter::once(path.to_owned())
        .chain(list.iter().filter(|p| !same(p, path)).cloned())
        .take(TYPED_MAX)
        .collect()
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

impl App {
    /// Remembers a folder reached by typing its path.
    pub(super) fn remember_typed(&mut self, path: &str) {
        let list = remember(&self.prefs.typed, path);
        if let Err(e) = self.prefs.update(|s| s.set_all("typed", &list)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
    }

    /// Folder a shell menu acts on: the single selected folder, or the open folder itself.
    fn pin_target(&self, names: &[String]) -> Option<String> {
        match names {
            [] if !self.is_home() => Some(self.model.path.clone()),
            [one] => {
                let e = self.model.entries.iter().find(|e| &e.name == one)?;
                e.is_dir.then(|| path::join(&self.model.path, one))
            }
            _ => None,
        }
    }

    /// Our item on top of the shell menu.
    pub(super) fn pin_menu_items(&self, names: &[String]) -> Vec<(u32, &'static str)> {
        let Some(target) = self.pin_target(names) else {
            return Vec::new();
        };
        let pinned = self.prefs.pins.iter().any(|p| same(p, &target));
        let label = if pinned {
            "Unpin from sidebar"
        } else {
            "Pin to sidebar"
        };
        vec![(PIN_CMD, label)]
    }

    pub(super) fn on_pin_menu(&mut self, id: u32, names: &[String]) {
        if id != PIN_CMD {
            return;
        }
        if let Some(target) = self.pin_target(names) {
            self.toggle_pin(&target);
        }
    }

    fn toggle_pin(&mut self, target: &str) {
        let mut pins = self.prefs.pins.clone();
        match pins.iter().position(|p| same(p, target)) {
            Some(i) => {
                pins.remove(i);
            }
            None => pins.push(target.to_owned()),
        }
        self.save_pins(pins);
    }

    fn save_pins(&mut self, pins: Vec<String>) {
        if let Err(e) = self.prefs.update(|s| s.set_all("pin", &pins)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
        self.rebuild_sidebar();
        self.dirty_chrome = true;
    }

    /// Right-click on a pinned sidebar folder: unpin, reorder, open in a new tab.
    pub(super) fn sidebar_menu(&mut self, item: usize, at: POINT) -> Result<()> {
        let Some(path) = self.side_items.get(item).and_then(|it| it.path.clone()) else {
            return Ok(());
        };
        let Some(pos) = self.prefs.pins.iter().position(|p| same(p, &path)) else {
            let id = popup(
                self.hwnd,
                at,
                &[
                    Item::action(NEW_TAB, "Open in new tab"),
                    Item::action(PIN_CMD, "Pin to sidebar"),
                ],
            );
            match id {
                Some(NEW_TAB) => self.new_tab(path, true)?,
                Some(PIN_CMD) => self.toggle_pin(&path),
                _ => {}
            }
            return self.render();
        };
        let n = self.prefs.pins.len();
        let items = [
            Item::action(NEW_TAB, "Open in new tab"),
            Item::Separator,
            Item::Action {
                id: MOVE_UP,
                label: "Move up",
                checked: false,
                enabled: pos > 0,
            },
            Item::Action {
                id: MOVE_DOWN,
                label: "Move down",
                checked: false,
                enabled: pos + 1 < n,
            },
            Item::Separator,
            Item::action(UNPIN, "Unpin from sidebar"),
        ];
        let mut pins = self.prefs.pins.clone();
        match popup(self.hwnd, at, &items) {
            Some(NEW_TAB) => self.new_tab(path, true)?,
            Some(UNPIN) => {
                pins.remove(pos);
                self.save_pins(pins);
            }
            Some(MOVE_UP) => {
                pins.swap(pos, pos - 1);
                self.save_pins(pins);
            }
            Some(MOVE_DOWN) => {
                pins.swap(pos, pos + 1);
                self.save_pins(pins);
            }
            _ => {}
        }
        self.render()
    }
}
