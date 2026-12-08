//! Quick launcher controller: open (Ctrl+K / global Win+Alt+E), type, pick, run.

use super::*;
use crate::i18n::ts;
use crate::launcher::{self, Item, Kind};
use crate::textfield::{FieldKey, FieldView, TextField};

#[path = "launcher_ctl_ops.rs"]
mod ops;
use std::cell::RefCell;
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

/// `WM_HOTKEY`.
pub(super) const WM_HOTKEY: u32 = 0x0312;
/// Posted by `luna-launcher.exe` when Win+Alt+E wakes an open Luna window.
pub(super) const WM_WAKE_LAUNCHER: u32 = WM_APP + 19;
const WM_RELOAD_HOTKEY: u32 = WM_APP + 20;
const HOTKEY_ID: i32 = 1;
const HOTKEY_PROBE_ID: i32 = 99;

thread_local! {
    /// Start-menu apps, scanned once per process on first use.
    static APPS: RefCell<Option<Vec<Item>>> = const { RefCell::new(None) };
}

pub(super) struct LauncherState {
    field: TextField,
    view: FieldView,
    base_items: Vec<Item>,
    pub(super) items: Vec<Item>,
    pub(super) results: Vec<usize>,
    hot: Option<usize>,
}

pub(super) fn sync_global_hotkey(hwnd: HWND, enabled: bool, spec: luna_core::hotkey::HotkeySpec) {
    if enabled {
        let _ = luna_core::hotkey::register(hwnd, HOTKEY_ID, spec);
    } else {
        luna_core::hotkey::unregister(hwnd, HOTKEY_ID);
    }
    luna_core::hotkey::notify_resident_reload(WM_RELOAD_HOTKEY);
}

pub(super) fn register_hotkey(hwnd: HWND) {
    let (enabled, spec) = luna_core::hotkey::load_config();
    sync_global_hotkey(hwnd, enabled, spec);
}

pub(super) fn capture_hotkey_event(
    hwnd: HWND,
    vk: VIRTUAL_KEY,
    current_enabled: bool,
    current_spec: luna_core::hotkey::HotkeySpec,
) -> std::result::Result<luna_core::hotkey::HotkeySpec, &'static str> {
    luna_core::hotkey::capture_hotkey(hwnd, HOTKEY_PROBE_ID, vk, current_enabled, current_spec)
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

impl App {
    /// Everything the launcher can find, best sources first, without duplicates.
    fn launcher_items(&self) -> Vec<Item> {
        let folder = |title: String, path: &str| Item {
            kind: Kind::Folder,
            title,
            detail: path.to_owned(),
            path: path.to_owned(),
        };
        let last = |p: &str| {
            path::segments(p)
                .last()
                .map_or_else(|| p.to_owned(), |(l, _)| l.clone())
        };
        let mut items: Vec<Item> = Vec::new();
        items.extend(self.prefs.pins.iter().map(|p| folder(last(p), p)));
        items.extend(
            self.places
                .iter()
                .map(|p| folder(ts(p.label).to_owned(), &p.path)),
        );
        items.extend(self.drives.iter().map(|d| folder(d.title(), &d.root)));
        items.extend(self.recent.iter().map(|r| Item {
            kind: if r.is_dir { Kind::Folder } else { Kind::File },
            title: r.name.clone(),
            detail: r.target.clone(),
            path: r.target.clone(),
        }));
        items.extend(self.prefs.typed.iter().map(|p| folder(last(p), p)));
        APPS.with(|a| {
            let mut a = a.borrow_mut();
            items.extend(
                a.get_or_insert_with(launcher::start_menu_apps)
                    .iter()
                    .cloned(),
            );
        });
        let mut seen: Vec<String> = Vec::new();
        items.retain(|it| {
            let dup = seen.iter().any(|p| same(p, &it.path));
            seen.push(it.path.clone());
            !dup
        });
        items
    }

    pub(super) fn launcher_open(&self) -> bool {
        self.launcher.is_some()
    }

    /// Ctrl+K / hotkey: show the launcher.
    pub(super) fn open_launcher(&mut self) -> Result<()> {
        self.end_edit()?;
        self.dismiss_menu()?;
        self.settings_open = false;
        self.shortcuts_open = false;
        let base_items = self.launcher_items();
        let freq = &self.view2.freq;
        let results =
            launcher::rank_with("", &base_items, launcher::MAX_RESULTS, |p| freq.bonus(p));
        self.launcher = Some(LauncherState {
            field: TextField::default(),
            view: FieldView::default(),
            items: base_items.clone(),
            base_items,
            results,
            hot: Some(0),
        });
        self.launcher_changed()
    }

    /// Typing on Home opens search immediately with the typed character.
    pub(super) fn open_launcher_with(&mut self, initial: char) -> Result<()> {
        self.open_launcher()?;
        if let Some(l) = self.launcher.as_mut() {
            l.field.insert(initial.encode_utf8(&mut [0; 4]));
        }
        self.launcher_changed()
    }

    pub(super) fn close_launcher(&mut self) -> Result<()> {
        self.launcher = None;
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    /// `WM_HOTKEY`: bring this window forward and open the launcher.
    pub(super) fn on_hotkey(&mut self) -> Result<()> {
        // SAFETY: Restoring and activating our own window (a hotkey grants foreground rights).
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.open_launcher()
    }

    /// Re-ranks and re-measures after typing, blending optional NTFS index matches.
    pub(super) fn launcher_changed(&mut self) -> Result<()> {
        let s = self.scene.scale;
        let w = self.scene.width as f32;
        let (dwrite, font) = (&self.gpu.dwrite, &self.fonts.body);
        let index_state = &mut self.view2.index;
        let freq = &self.view2.freq;
        let lp = &self.view2.launcher_prefs;
        let recent_top = freq.top_recent_paths(12);
        if let Some(l) = self.launcher.as_mut() {
            let query = l.field.text().to_owned();
            let mut pool: Vec<Item> = l
                .base_items
                .iter()
                .filter(|it| !lp.is_hidden(&it.path))
                .cloned()
                .collect();
            if index_state.enabled && query.trim().chars().count() >= 2 {
                for hit in
                    index_state
                        .index
                        .search_accessible(&query, 16, &mut index_state.access_cache)
                {
                    if !lp.is_hidden(&hit.path) && !pool.iter().any(|it| same(&it.path, &hit.path))
                    {
                        pool.push(Item {
                            kind: if hit.is_dir { Kind::Folder } else { Kind::File },
                            title: hit.name,
                            detail: hit.path.clone(),
                            path: hit.path,
                        });
                    }
                }
            }
            l.items = pool;
            let empty_q = query.trim().is_empty();
            l.results = launcher::rank_with(&query, &l.items, launcher::MAX_RESULTS, |p| {
                let mut b = freq.bonus(p);
                if lp.is_pinned(p) {
                    b = b.saturating_add(20_000);
                }
                if empty_q {
                    if let Some(pos) = recent_top.iter().position(|r| same(r, p)) {
                        b = b.saturating_add(10_000 - (pos as u32) * 200);
                    }
                }
                b
            });
            l.hot = (!l.results.is_empty()).then_some(0);
            let (fx0, _, fx1, _) = launcher::field_rect(w, s, l.results.len());
            let avail = fx1 - fx0 - 2.0 * paint::FIELD_PAD_DIP * s;
            l.view = l
                .field
                .view(avail, |t| luna_ui::measure(dwrite, font, t).unwrap_or(0.0));
        }
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    /// Keys while open (all swallowed). `None` when closed and the key isn't Ctrl+K.
    pub(super) fn launcher_key(
        &mut self,
        vk: VIRTUAL_KEY,
        ctrl: bool,
        shift: bool,
    ) -> Option<Result<bool>> {
        if self.launcher.is_none() {
            return (ctrl && vk.0 == u16::from(b'K')).then(|| self.open_launcher().map(|()| true));
        }
        let r = match vk {
            VK_ESCAPE => self.close_launcher(),
            _ if ctrl && vk.0 == u16::from(b'P') => self.toggle_pin_selected_launcher(),
            _ if ctrl && vk.0 == u16::from(b'H') => self.hide_selected_launcher(),
            VK_UP | VK_DOWN => {
                if let Some(l) = self.launcher.as_mut() {
                    let n = l.results.len();
                    if n > 0 {
                        let cur = l.hot.unwrap_or(0);
                        l.hot = Some(if vk == VK_DOWN {
                            (cur + 1) % n
                        } else {
                            (cur + n - 1) % n
                        });
                    }
                }
                self.dirty_chrome = true;
                self.request_frame_ok()
            }
            VK_RETURN => self.run_launcher(None, ctrl),
            _ => {
                let Some(key) = edit_ctl::key_of(vk, ctrl) else {
                    return Some(Ok(true));
                };
                let hwnd = self.hwnd;
                let result = self.launcher.as_mut().map(|l| {
                    l.field.key(
                        key,
                        ctrl,
                        shift,
                        || luna_core::clipboard::get_text(hwnd),
                        |t| {
                            let _ = luna_core::clipboard::set_text(hwnd, t);
                        },
                    )
                });
                match result {
                    Some(FieldKey::Edited | FieldKey::Moved) => self.launcher_changed(),
                    _ => Ok(()),
                }
            }
        };
        Some(r.map(|()| true))
    }

    /// Typed characters while open. `None` when the launcher is closed.
    pub(super) fn launcher_char(&mut self, ch: char) -> Option<Result<bool>> {
        let l = self.launcher.as_mut()?;
        if !ch.is_control() {
            l.field.insert(ch.encode_utf8(&mut [0; 4]));
        }
        Some(self.launcher_changed().map(|()| true))
    }

    /// Click while open: runs a result, closes when outside. `false` when closed.
    pub(super) fn launcher_click(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(l) = &self.launcher else {
            return Ok(false);
        };
        let s = self.scene.scale;
        match launcher::hit(self.scene.width as f32, s, l.results.len(), x, y) {
            Err(()) => self.close_launcher()?,
            Ok(Some(i)) => self.run_launcher(Some(i), false)?,
            Ok(None) => {}
        }
        Ok(true)
    }

    /// Hover highlight. `false` when closed.
    pub(super) fn launcher_hover(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(l) = &self.launcher else {
            return Ok(false);
        };
        let s = self.scene.scale;
        if let Ok(Some(i)) = launcher::hit(self.scene.width as f32, s, l.results.len(), x, y) {
            if l.hot != Some(i) {
                if let Some(l) = self.launcher.as_mut() {
                    l.hot = Some(i);
                }
                self.dirty_chrome = true;
                self.request_frame();
            }
        }
        Ok(true)
    }

    fn record_launcher_pick(&mut self, target: &str) {
        let now = luna_core::launcher_freq::unix_now();
        self.view2.freq.record(target, now);
        if let Some(path) = luna_core::launcher_freq::default_path() {
            let _ = self.view2.freq.save(&path);
        }
    }

    /// Opens result `pick` (or the highlighted one), or reveals its parent folder when `reveal` is set.
    fn run_launcher(&mut self, pick: Option<usize>, reveal: bool) -> Result<()> {
        let Some(l) = self.launcher.take() else {
            return Ok(());
        };
        self.dirty_chrome = true;
        let Some(item) = pick
            .or(l.hot)
            .and_then(|i| l.results.get(i))
            .and_then(|&i| l.items.get(i))
            .cloned()
        else {
            return self.request_frame_ok();
        };
        self.record_launcher_pick(&item.path);
        if reveal {
            let p = std::path::Path::new(&item.path);
            if let Some(parent) = p.parent().filter(|par| !par.as_os_str().is_empty()) {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.open_and_reveal(parent.to_string_lossy().into_owned(), name, false, true);
                return self.request_frame_ok();
            }
        }
        match item.kind {
            Kind::Folder => self.navigate(item.path, true),
            Kind::File | Kind::App => {
                let wide = path::to_wide_z(&item.path);
                // SAFETY: `wide` is NUL-terminated; the shell opens the file or shortcut.
                unsafe {
                    ShellExecuteW(
                        Some(self.hwnd),
                        w!("open"),
                        PCWSTR(wide.as_ptr()),
                        None,
                        None,
                        SW_SHOWNORMAL,
                    )
                };
            }
        }
        self.request_frame_ok()
    }
}
