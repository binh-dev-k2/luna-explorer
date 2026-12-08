//! Background search index controller (`SearchIndex` + NTFS MFT/USN worker, 0% CPU when idle).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use super::*;
use luna_core::index_rules::{
    build_or_update_with_rules, is_battery_saver_on, normalize_exclude, prune_index,
};
use luna_core::ntfs_access::DirAccessCache;
use luna_core::ntfs_index::BuildReport;
use luna_core::ntfs_store::{default_path, SearchIndex};
use luna_core::shellx;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Posted when the background NTFS index build/refresh finishes.
pub(super) const WM_INDEX: u32 = WM_APP + 18;

pub(super) struct IndexState {
    pub enabled: bool,
    pub building: bool,
    pub index: SearchIndex,
    pub access_cache: DirAccessCache,
    pub access_denied: usize,
    pub used_fallback: bool,
    pub battery_paused: bool,
    manual_enable: bool,
    cancel: Option<Arc<AtomicBool>>,
    tx: Sender<BuildReport>,
    rx: Receiver<BuildReport>,
}

impl Default for IndexState {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            enabled: crate::display::opts().search_index,
            building: false,
            index: SearchIndex::default(),
            access_cache: DirAccessCache::default(),
            access_denied: 0,
            used_fallback: false,
            battery_paused: false,
            manual_enable: false,
            cancel: None,
            tx,
            rx,
        }
    }
}

impl IndexState {
    pub fn cancel_worker(&mut self) {
        if let Some(tok) = self.cancel.take() {
            tok.store(true, Ordering::Relaxed);
        }
    }
}

/// Background crawler runs only when index is enabled and neither manually paused nor on Battery Saver.
pub(super) fn should_run_indexer(enabled: bool, paused: bool, battery_saver: bool) -> bool {
    enabled && !paused && !battery_saver
}

impl App {
    /// Starts background NTFS index loading/updating only when user enabled it in Settings.
    pub(super) fn init_search_index(&mut self) {
        let d = crate::display::opts();
        self.view2.index.enabled = d.search_index;
        if !d.search_index {
            return;
        }
        let battery = is_battery_saver_on();
        self.view2.index.battery_paused = battery;
        if should_run_indexer(d.search_index, d.index_paused, battery) {
            self.start_index_worker();
        } else if let Some(mut cached) = default_path().as_deref().and_then(SearchIndex::load) {
            prune_index(
                &mut cached,
                !d.index_system_folders,
                &self.prefs.index_excludes,
            );
            self.view2.index.index = cached;
        }
    }

    /// Settings toggle for Search index (`Off` by default).
    pub(super) fn set_search_index(&mut self, on: bool) {
        self.view2.index.cancel_worker();
        self.view2.index.enabled = on;
        let mut d = crate::display::opts();
        d.search_index = on;
        if on {
            d.index_paused = false;
        }
        crate::display::set(d);
        if let Err(e) = self.prefs.update(|s| d.store(s)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
        if !on {
            self.view2.index.building = false;
            self.view2.index.manual_enable = false;
            self.view2.index.battery_paused = false;
            self.view2.index.index = SearchIndex::default();
            self.view2.index.access_cache.clear();
            self.view2.index.access_denied = 0;
            self.view2.index.used_fallback = false;
            self.flash = Some(crate::i18n::ts("Search index disabled").to_owned());
        } else {
            self.view2.index.manual_enable = true;
            let battery = is_battery_saver_on();
            self.view2.index.battery_paused = battery;
            if battery {
                self.flash = Some(crate::i18n::ts("Index paused (Battery Saver)").to_owned());
            } else {
                self.start_index_worker();
                self.flash = Some(crate::i18n::ts("Indexing drives\u{2026}").to_owned());
            }
        }
        self.dirty_status = true;
        self.dirty_chrome = true;
    }

    pub(super) fn set_index_paused(&mut self, paused: bool) {
        let mut d = crate::display::opts();
        d.index_paused = paused;
        crate::display::set(d);
        if let Err(e) = self.prefs.update(|s| d.store(s)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
        if paused {
            self.view2.index.cancel_worker();
            self.view2.index.building = false;
            self.flash = Some(crate::i18n::ts("Indexing paused").to_owned());
        } else if d.search_index {
            let battery = is_battery_saver_on();
            self.view2.index.battery_paused = battery;
            if battery {
                self.flash = Some(crate::i18n::ts("Index paused (Battery Saver)").to_owned());
            } else {
                self.start_index_worker();
                self.flash = Some(crate::i18n::ts("Indexing resumed").to_owned());
            }
        }
        self.dirty_status = true;
        self.dirty_chrome = true;
    }

    pub(super) fn rebuild_index(&mut self) {
        self.view2.index.cancel_worker();
        self.view2.index.index = SearchIndex::default();
        self.view2.index.access_cache.clear();
        if let Some(p) = default_path() {
            let _ = std::fs::remove_file(p);
        }
        let mut d = crate::display::opts();
        d.search_index = true;
        d.index_paused = false;
        crate::display::set(d);
        let _ = self.prefs.update(|s| d.store(s));
        self.view2.index.enabled = true;
        self.view2.index.battery_paused = false;
        self.start_index_worker();
        self.flash = Some(crate::i18n::ts("Rebuilding search index\u{2026}").to_owned());
        self.dirty_status = true;
        self.dirty_chrome = true;
    }

    pub(super) fn clear_index_off(&mut self) {
        self.view2.index.cancel_worker();
        self.view2.index.building = false;
        self.view2.index.enabled = false;
        self.view2.index.battery_paused = false;
        self.view2.index.index = SearchIndex::default();
        self.view2.index.access_cache.clear();
        self.view2.index.access_denied = 0;
        self.view2.index.used_fallback = false;
        if let Some(p) = default_path() {
            let _ = std::fs::remove_file(p);
        }
        let mut d = crate::display::opts();
        d.search_index = false;
        d.index_paused = false;
        crate::display::set(d);
        let _ = self.prefs.update(|s| d.store(s));
        self.flash = Some(crate::i18n::ts("Search index cleared").to_owned());
        self.dirty_status = true;
        self.dirty_chrome = true;
    }

    pub(super) fn add_exclude_folder(&mut self) {
        let Some(picked) = shellx::pick_folder(self.hwnd) else {
            return;
        };
        let norm = normalize_exclude(&picked);
        if norm.is_empty() || self.prefs.index_excludes.iter().any(|x| x == &norm) {
            return;
        }
        let mut next = self.prefs.index_excludes.clone();
        next.push(norm);
        if let Err(e) = self.prefs.update(|s| s.set_all("index_exclude", &next)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
            return;
        }
        let skip_sys = !crate::display::opts().index_system_folders;
        prune_index(
            &mut self.view2.index.index,
            skip_sys,
            &self.prefs.index_excludes,
        );
        if let Some(p) = default_path().as_deref() {
            if self.view2.index.enabled {
                let _ = self.view2.index.index.save(p);
            }
        }
        self.dirty_chrome = true;
    }

    pub(super) fn reinclude_exclude_folder(&mut self, i: usize) {
        if i >= self.prefs.index_excludes.len() {
            return;
        }
        let mut next = self.prefs.index_excludes.clone();
        next.remove(i);
        let _ = self.prefs.update(|s| s.set_all("index_exclude", &next));
        if self.view2.index.enabled {
            self.rebuild_index();
        }
        self.dirty_chrome = true;
    }

    pub(super) fn reset_excludes_and_rebuild(&mut self) {
        let _ = self.prefs.update(|s| s.set_all("index_exclude", &[]));
        let mut d = crate::display::opts();
        d.index_system_folders = false;
        crate::display::set(d);
        let _ = self.prefs.update(|s| d.store(s));
        if self.view2.index.enabled {
            self.rebuild_index();
        }
        self.dirty_chrome = true;
    }

    pub(super) fn start_index_worker(&mut self) {
        self.view2.index.cancel_worker();
        let cancel = Arc::new(AtomicBool::new(false));
        self.view2.index.cancel = Some(Arc::clone(&cancel));
        self.view2.index.building = true;
        let skip_sys = !crate::display::opts().index_system_folders;
        let excludes = self.prefs.index_excludes.clone();
        let tx = self.view2.index.tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let store_path = default_path();
            let cached = store_path.as_deref().and_then(SearchIndex::load);
            let report = build_or_update_with_rules(cached, skip_sys, &excludes, &cancel);
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            if let Some(p) = store_path.as_deref() {
                let _ = report.index.save(p);
            }
            let _ = tx.send(report);
            // SAFETY: Posts completion wake-up to main window; harmlessly ignored if closed.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_INDEX,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }

    pub(super) fn on_power_saving_changed(&mut self, active: bool) -> Result<()> {
        let was_battery = self.view2.index.battery_paused;
        self.view2.index.battery_paused = active;
        let d = crate::display::opts();
        let next_flash = battery_saver_flash(d.search_index, d.index_paused, was_battery, active);
        if active {
            self.view2.index.cancel_worker();
            self.view2.index.building = false;
        } else if was_battery && should_run_indexer(d.search_index, d.index_paused, false) {
            self.start_index_worker();
        }
        if let Some(msg) = next_flash {
            self.flash = Some(crate::i18n::ts(msg).to_owned());
        }
        if was_battery != active {
            self.dirty_status = true;
            self.dirty_chrome = true;
            self.request_frame();
        }
        Ok(())
    }

    /// Handles `WM_INDEX` posted when background indexing finishes.
    pub(super) fn on_index_ready(&mut self) -> Result<()> {
        let mut latest = None;
        while let Ok(r) = self.view2.index.rx.try_recv() {
            latest = Some(r);
        }
        let Some(report) = latest else {
            return Ok(());
        };
        if !self.view2.index.enabled {
            return Ok(());
        }
        let count = report.index.total_entries();
        self.view2.index.building = false;
        self.view2.index.access_denied = report.access_denied;
        self.view2.index.used_fallback = report.used_fallback;
        self.view2.index.index = report.index;
        self.view2.index.access_cache.clear();
        self.flash = Some(index_ready_msg(count, report.access_denied));
        self.dirty_status = true;
        if report.access_denied > 0 && std::mem::take(&mut self.view2.index.manual_enable) {
            self.ask_elevate(luna_core::elevate::AdminJob::Index);
        }
        if self.launcher_open() {
            self.launcher_changed()?;
        }
        self.request_frame_ok()
    }
}

fn index_ready_msg(count: usize, access_denied: usize) -> String {
    let vi = crate::display::opts().lang == crate::i18n::Lang::Vietnamese;
    if access_denied > 0 {
        if vi {
            format!("Đã lập chỉ mục {count} mục (cần quyền Admin để đọc MFT đầy đủ)")
        } else {
            format!("Indexed {count} items (admin needed for full MFT)")
        }
    } else if vi {
        format!("Chỉ mục tìm kiếm sẵn sàng ({count} mục)")
    } else {
        format!("Search index ready ({count} items)")
    }
}

fn battery_saver_flash(
    enabled: bool,
    manual_paused: bool,
    was_battery: bool,
    active: bool,
) -> Option<&'static str> {
    if !enabled {
        return None;
    }
    if active && !was_battery {
        Some("Index paused (Battery Saver)")
    } else if !active && was_battery && !manual_paused {
        Some("Indexing resumed")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{battery_saver_flash, should_run_indexer};

    #[test]
    fn indexer_respects_enabled_pause_and_battery_saver() {
        assert!(should_run_indexer(true, false, false));
        assert!(!should_run_indexer(false, false, false));
        assert!(!should_run_indexer(true, true, false));
        assert!(!should_run_indexer(true, false, true));
    }

    #[test]
    fn battery_saver_transition_pauses_and_resumes_only_when_auto_paused() {
        assert_eq!(
            battery_saver_flash(true, false, false, true),
            Some("Index paused (Battery Saver)")
        );
        assert_eq!(
            battery_saver_flash(true, false, true, false),
            Some("Indexing resumed")
        );
        assert_eq!(battery_saver_flash(true, true, true, false), None);
        assert_eq!(battery_saver_flash(false, false, false, true), None);
    }
}
