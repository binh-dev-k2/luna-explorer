//! Background search index controller (`SearchIndex` + NTFS MFT/USN worker, 0% CPU when idle).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use super::*;
use luna_core::ntfs_access::DirAccessCache;
use luna_core::ntfs_index::{build_or_update, BuildReport};
use luna_core::ntfs_store::{default_path, SearchIndex};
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

impl App {
    /// Starts background NTFS index loading/updating only when user enabled it in Settings.
    pub(super) fn init_search_index(&mut self) {
        let on = crate::display::opts().search_index;
        self.view2.index.enabled = on;
        if on {
            self.start_index_worker();
        }
    }

    /// Settings toggle for Search index (`Off` by default).
    pub(super) fn set_search_index(&mut self, on: bool) {
        self.view2.index.cancel_worker();
        self.view2.index.enabled = on;
        let mut d = crate::display::opts();
        d.search_index = on;
        crate::display::set(d);
        if let Err(e) = self.prefs.update(|s| d.store(s)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
        if !on {
            self.view2.index.building = false;
            self.view2.index.manual_enable = false;
            self.view2.index.index = SearchIndex::default();
            self.view2.index.access_cache.clear();
            self.view2.index.access_denied = 0;
            self.view2.index.used_fallback = false;
            self.flash = Some(crate::i18n::ts("Search index disabled").to_owned());
        } else {
            self.view2.index.manual_enable = true;
            self.start_index_worker();
            self.flash = Some(crate::i18n::ts("Indexing drives\u{2026}").to_owned());
        }
        self.dirty_status = true;
        self.dirty_chrome = true;
    }

    fn start_index_worker(&mut self) {
        self.view2.index.cancel_worker();
        let cancel = Arc::new(AtomicBool::new(false));
        self.view2.index.cancel = Some(Arc::clone(&cancel));
        self.view2.index.building = true;
        let tx = self.view2.index.tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let store_path = default_path();
            let cached = store_path.as_deref().and_then(SearchIndex::load);
            let report = build_or_update(cached, &cancel);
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
        self.render()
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
