//! Persisted preferences (pinned folders, columns) and the sidebar pin commands.

use super::*;
use crate::columns::{self, ColCfg};
use luna_core::settings::{self, Settings};
use std::collections::HashMap;

use super::extras_ctl::PIN_CMD;

pub(super) const WM_PIN_STATUS: u32 = WM_APP + 25;

#[path = "sidebar_menu.rs"]
mod sidebar_menu;

pub(super) struct Prefs {
    path: Option<std::path::PathBuf>,
    pub pins: Vec<String>,
    pub favorites: Vec<String>,
    /// Availability cache `(exists, is_dir)` checked off-thread (lowercase path -> state).
    pub pin_status: HashMap<String, (bool, bool)>,
    pub pin_status_rx: std::sync::mpsc::Receiver<Vec<(String, bool, bool)>>,
    pub pin_status_tx: std::sync::mpsc::Sender<Vec<(String, bool, bool)>>,
    /// Paths typed into the address bar, newest first.
    pub typed: Vec<String>,
    /// Past recursive search queries, newest first.
    pub search_hist: Vec<String>,
    /// Custom lowercase-normalized folders excluded from search index.
    pub index_excludes: Vec<String>,
    /// Global launcher hotkey text (`Win+Alt+E` by default).
    pub launcher_hotkey: String,
}

impl Prefs {
    /// Reads the settings file and applies the column setup.
    pub fn load() -> Self {
        let path = settings::default_path();
        let s = path.as_deref().map(Settings::load).unwrap_or_default();
        columns::set_cfg(ColCfg::load(&s));
        let mut d = crate::display::Display::load(&s);
        d.wsl_available = luna_core::places::which_wsl();
        super::settings_ctl::apply_loaded(d);
        let (pin_status_tx, pin_status_rx) = std::sync::mpsc::channel();
        Self {
            path,
            pins: s.all("pin"),
            favorites: s.all("favorite"),
            pin_status: HashMap::new(),
            pin_status_rx,
            pin_status_tx,
            typed: s.all("typed"),
            search_hist: s.all("search_hist"),
            index_excludes: s.all("index_exclude"),
            launcher_hotkey: s
                .get(luna_core::hotkey::HOTKEY_SETTING_KEY)
                .filter(|v| luna_core::hotkey::HotkeySpec::parse(v).is_ok())
                .unwrap_or(luna_core::hotkey::DEFAULT_HOTKEY)
                .to_owned(),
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
        self.favorites = s.all("favorite");
        self.typed = s.all("typed");
        self.search_hist = s.all("search_hist");
        self.index_excludes = s.all("index_exclude");
        self.launcher_hotkey = s
            .get(luna_core::hotkey::HOTKEY_SETTING_KEY)
            .filter(|v| luna_core::hotkey::HotkeySpec::parse(v).is_ok())
            .unwrap_or(luna_core::hotkey::DEFAULT_HOTKEY)
            .to_owned();
        s.save(&path).map_err(|e| {
            windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string())
        })
    }

    pub fn get(&self, key: &str) -> Option<String> {
        let path = self.path.as_deref()?;
        Settings::load(path).get(key).map(str::to_owned)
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
    /// Remembers a folder reached by typing its path (unless history recording is disabled).
    pub(super) fn remember_typed(&mut self, path: &str) {
        if !crate::display::opts().remember_history {
            return;
        }
        let list = remember(&self.prefs.typed, path);
        if let Err(e) = self.prefs.update(|s| s.set_all("typed", &list)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
    }

    /// Remembers a search query (unless history recording is disabled).
    pub(super) fn remember_search(&mut self, query: &str) {
        if !crate::display::opts().remember_history || query.trim().is_empty() {
            return;
        }
        let list = remember(&self.prefs.search_hist, query.trim());
        if let Err(e) = self.prefs.update(|s| s.set_all("search_hist", &list)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
    }

    pub(super) fn clear_typed_history(&mut self) {
        self.edit.suggest.clear();
        if let Err(e) = self.prefs.update(|s| s.set_all("typed", &[])) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
    }

    pub(super) fn clear_search_history(&mut self) {
        if let Err(e) = self.prefs.update(|s| s.set_all("search_hist", &[])) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
    }

    /// Folder a shell menu acts on: the single selected folder, or the open folder itself.
    fn pin_target(&self, names: &[String]) -> Option<String> {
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
        vec![(PIN_CMD, crate::i18n::ts(label))]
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

    pub(super) fn save_pins(&mut self, pins: Vec<String>) {
        if let Some(pg) = self.view2.pages.pages.get_mut(self.view2.pages.active) {
            pg.pins = pins.clone();
            self.view2.save_pages();
        }
        if let Err(e) = self.prefs.update(|s| s.set_all("pin", &pins)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
        self.check_pin_availability();
        self.rebuild_sidebar();
        self.dirty_chrome = true;
    }

    pub(super) fn is_favorited(&self, path: &str) -> bool {
        self.prefs.favorites.iter().any(|f| same(f, path))
    }

    pub(super) fn toggle_favorite(&mut self, target: &str) {
        let mut favs = self.prefs.favorites.clone();
        let removed = match favs.iter().position(|f| same(f, target)) {
            Some(i) => {
                favs.remove(i);
                true
            }
            None => {
                favs.push(target.to_owned());
                false
            }
        };
        if let Err(e) = self.prefs.update(|s| s.set_all("favorite", &favs)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        } else {
            self.flash = Some(
                crate::i18n::ts(if removed {
                    "Removed from Favorites"
                } else {
                    "Added to Favorites"
                })
                .to_owned(),
            );
        }
        self.check_pin_availability();
        self.rebuild_sidebar();
        self.dirty_status = true;
        self.dirty_chrome = true;
    }

    pub(super) fn remove_from_pins_or_favs(&mut self, target: &str) {
        let mut changed = false;
        if let Some(i) = self.prefs.pins.iter().position(|p| same(p, target)) {
            let mut pins = self.prefs.pins.clone();
            pins.remove(i);
            let _ = self.prefs.update(|s| s.set_all("pin", &pins));
            changed = true;
        }
        if let Some(i) = self.prefs.favorites.iter().position(|f| same(f, target)) {
            let mut favs = self.prefs.favorites.clone();
            favs.remove(i);
            let _ = self.prefs.update(|s| s.set_all("favorite", &favs));
            changed = true;
        }
        if changed {
            self.flash = Some(crate::i18n::ts("Removed from list").to_owned());
            self.rebuild_sidebar();
            self.dirty_status = true;
            self.dirty_chrome = true;
        }
    }

    pub(super) fn check_pin_availability(&self) {
        let mut paths = self.prefs.pins.clone();
        paths.extend(self.prefs.favorites.iter().cloned());
        if paths.is_empty() {
            return;
        }
        let tx = self.prefs.pin_status_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let out: Vec<(String, bool, bool)> = paths
                .into_iter()
                .map(|p| {
                    let meta = std::fs::symlink_metadata(&p);
                    let (exists, is_dir) = match meta {
                        Ok(m) => (true, m.is_dir()),
                        Err(_) => (false, std::path::Path::new(&p).extension().is_none()),
                    };
                    (p.to_lowercase(), exists, is_dir)
                })
                .collect();
            let _ = tx.send(out);
            // SAFETY: Wakes UI thread when background pin/favorite existence scan finishes.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut std::ffi::c_void)),
                    WM_PIN_STATUS,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }

    pub(super) fn on_pin_status(&mut self) -> Result<()> {
        let mut latest = None;
        while let Ok(v) = self.prefs.pin_status_rx.try_recv() {
            latest = Some(v);
        }
        if let Some(rows) = latest {
            self.prefs.pin_status.clear();
            for (k, ex, dir) in rows {
                self.prefs.pin_status.insert(k, (ex, dir));
            }
            self.rebuild_sidebar();
            self.paint_sidebar()?;
            self.request_frame();
        }
        Ok(())
    }

    /// Sidebar point (window coordinates) where a drop pins folders.
    pub(super) fn in_pin_zone(&self, x: f32, y: f32) -> bool {
        let top = self.scene.content_top() as f32;
        let bot = top + self.scene.side_height() as f32;
        x >= 0.0
            && x < self.scene.sidebar_w as f32
            && y >= top
            && y < bot
            && sidebar::is_pin_zone(&self.side_items, y - top)
    }

    /// `WM_PINDROP`: pin every dropped folder not pinned yet (or upload to MTP drop target).
    pub(super) fn on_pin_drop(&mut self) -> Result<()> {
        let dropped: Vec<String> = self.drag.pin_drop.borrow_mut().drain(..).collect();
        if let Some(dest) = dropped
            .first()
            .and_then(|s| s.strip_prefix(luna_core::dnd::MTP_DROP_PREFIX))
        {
            return self.mtp_drop_upload(dest.to_owned(), dropped[1..].to_vec());
        }
        let mut pins = self.prefs.pins.clone();
        let before = pins.len();
        for p in dropped {
            let is_dir = std::path::Path::new(&p).is_dir();
            if is_dir && !pins.iter().any(|q| same(q, &p)) {
                pins.push(p);
            }
        }
        let added = pins.len() - before;
        if added == 0 {
            self.flash = Some("Only folders can be pinned".to_owned());
            self.dirty_status = true;
            return self.request_frame_ok();
        }
        self.save_pins(pins);
        self.flash = Some(if added == 1 {
            "Pinned to the sidebar".to_owned()
        } else {
            crate::i18n::pinned_n(added)
        });
        self.request_frame_ok()
    }

    /// Mouse down on a pinned sidebar folder: it may be dragged to a new position.
    pub(super) fn press_pin(&mut self, item: usize) {
        let pinned = self
            .side_items
            .get(item)
            .is_some_and(|it| it.kind == sidebar::ItemKind::Pinned);
        self.side_drag = pinned.then_some(item);
    }

    /// Mouse move while a pinned folder is pressed: moves it over the pin under the pointer.
    pub(super) fn drag_pin(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(from) = self.side_drag else {
            return Ok(false);
        };
        // SAFETY: Reads this thread's mouse button state.
        if unsafe {
            GetKeyState(i32::from(
                windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON.0,
            ))
        } >= 0
        {
            self.side_drag = None;
            return Ok(false);
        }
        let Some(sidebar::SideHit::Item(to)) = self.sidebar_hit(x, y) else {
            return Ok(true);
        };
        let is_pin = |i: usize| {
            self.side_items
                .get(i)
                .is_some_and(|it| it.kind == sidebar::ItemKind::Pinned)
        };
        if to == from || !is_pin(to) {
            return Ok(true);
        }
        let first = (0..self.side_items.len()).find(|&i| is_pin(i)).unwrap_or(0);
        let (a, b) = (from - first, to - first);
        let mut pins = self.prefs.pins.clone();
        if a < pins.len() && b < pins.len() {
            let moved = pins.remove(a);
            pins.insert(b, moved);
            self.save_pins(pins);
            self.side_drag = Some(to);
            self.side_hover = Some(sidebar::SideHit::Item(to));
            self.request_frame();
        }
        Ok(true)
    }
}
