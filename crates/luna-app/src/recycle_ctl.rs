//! Recycle Bin controller: async COM enumeration, live shell watcher, restore/delete/empty,
//! and launching Windows Network Explorer.

use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};

use super::*;
use crate::i18n::ts;
use crate::recycle::{self, RECYCLE_BIN};
use luna_core::ops::OpOutcome;
use luna_core::recycle::{self as core_recycle, RecycleItem, RecycleWatcher};
use luna_core::CoreError;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MESSAGEBOX_STYLE,
};

/// Posted by `SHChangeNotifyRegister` when items in the Recycle Bin change.
pub(super) const WM_RECYCLE_CHANGED: u32 = WM_APP + 13;
/// Posted by background Recycle Bin listing workers when results are queued.
pub(super) const WM_RECYCLE_LOADED: u32 = WM_APP + 14;

type ListMsg = (u64, std::result::Result<Vec<RecycleItem>, CoreError>);

pub(super) struct RecycleState {
    pub all: Vec<RecycleItem>,
    pub visible: Vec<RecycleItem>,
    gen: u64,
    tx: Sender<ListMsg>,
    rx: Receiver<ListMsg>,
    watcher: Option<RecycleWatcher>,
}

impl RecycleState {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            all: Vec::new(),
            visible: Vec::new(),
            gen: 0,
            tx,
            rx,
            watcher: None,
        }
    }
}

impl App {
    pub(super) fn is_recycle(&self) -> bool {
        self.model.path == RECYCLE_BIN
    }

    /// Starts enumerating the Recycle Bin on a worker thread. When `in_place` is `true`,
    /// existing items stay visible until the fresh list lands (watcher refresh).
    pub(super) fn open_recycle(&mut self, in_place: bool) {
        if !in_place {
            self.model.show_virtual(RECYCLE_BIN, LoadState::Loading);
            self.recycle.all.clear();
            self.recycle.visible.clear();
        }
        self.recycle.gen += 1;
        let gen = self.recycle.gen;
        let tx = self.recycle.tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let res = core_recycle::list();
            // A closed receiver only means the window is gone.
            let _ = tx.send((gen, res));
            // SAFETY: Posting to our window from a worker thread.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_RECYCLE_LOADED,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }

    /// Applies finished Recycle Bin enumeration results and restores selection/scroll.
    pub(super) fn on_recycle_loaded(&mut self) -> Result<()> {
        let mut latest = None;
        while let Ok((gen, res)) = self.recycle.rx.try_recv() {
            if gen == self.recycle.gen {
                latest = Some(res);
            }
        }
        let Some(res) = latest else {
            return Ok(());
        };
        if !self.is_recycle() {
            return Ok(());
        }
        match res {
            Ok(items) => {
                self.recycle.all = items;
                self.sync_recycle_view();
                self.model.state = LoadState::Ready;
                self.apply_restore();
                self.update_preview();
            }
            Err(e) => {
                self.recycle.all.clear();
                self.recycle.visible.clear();
                self.model.entries.clear();
                self.model.state = LoadState::Failed(e.to_string());
            }
        }
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.render()
    }

    /// Filters and sorts cached `recycle.all` into `recycle.visible` and `model.entries`.
    pub(super) fn sync_recycle_view(&mut self) {
        let needle = self.model.filter().to_lowercase();
        let mut vis: Vec<RecycleItem> = self
            .recycle
            .all
            .iter()
            .filter(|it| {
                needle.is_empty()
                    || it.name.to_lowercase().contains(&needle)
                    || it.original_dir.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect();
        recycle::sort_items(&mut vis, self.model.sort, self.model.descending);
        self.model.entries = vis.iter().map(recycle::to_file_entry).collect();
        self.recycle.visible = vis;
    }

    /// Keeps `SHChangeNotifyRegister` active only while Recycle Bin is on screen (0% idle overhead).
    pub(super) fn sync_recycle_watcher(&mut self) {
        if self.is_recycle() {
            if self.recycle.watcher.is_none() {
                self.recycle.watcher = RecycleWatcher::start(self.hwnd, WM_RECYCLE_CHANGED);
            }
        } else {
            self.recycle.watcher = None;
        }
    }

    /// Handles `WM_RECYCLE_CHANGED` by refreshing the open Recycle Bin view in place.
    pub(super) fn on_recycle_changed(&mut self) {
        if !self.is_recycle() {
            return;
        }
        let names = self.selected_names();
        let focus = self
            .sel
            .focus
            .and_then(|i| self.model.entries.get(i))
            .map(|e| e.name.clone());
        self.restore = Some(Restore {
            offset: self.vp.offset,
            names,
            focus,
            reveal: false,
        });
        self.open_recycle(true);
    }

    fn selected_recycle_items(&self) -> Vec<RecycleItem> {
        let mut idx = self.sel.indices();
        if idx.is_empty() {
            idx.extend(self.sel.focus);
        }
        idx.into_iter()
            .filter_map(|i| self.recycle.visible.get(i).cloned())
            .collect()
    }

    pub(super) fn restore_recycle_selected(&mut self) {
        let items = self.selected_recycle_items();
        if items.is_empty() {
            return;
        }
        self.run_recycle_op("Restored", move |owner| {
            core_recycle::restore(&items, Some(owner), true)
        });
    }

    pub(super) fn delete_recycle_selected(&mut self) {
        let items = self.selected_recycle_items();
        if items.is_empty() {
            return;
        }
        let names: Vec<String> = items.iter().map(|it| it.name.clone()).collect();
        let msg = path::to_wide_z(&crate::i18n::confirm_delete_permanent(&names));
        let title = path::to_wide_z(ts("Delete permanently"));
        let style = MESSAGEBOX_STYLE(MB_YESNO.0 | MB_ICONWARNING.0 | MB_DEFBUTTON2.0);
        // SAFETY: `msg` and `title` are NUL-terminated UTF-16 strings; `self.hwnd` is the owner window.
        let choice = unsafe {
            MessageBoxW(
                Some(self.hwnd),
                PCWSTR(msg.as_ptr()),
                PCWSTR(title.as_ptr()),
                style,
            )
        };
        if choice != IDYES {
            return;
        }
        self.run_recycle_op("Deleted permanently", move |owner| {
            core_recycle::delete_permanently(&items, Some(owner), true)
        });
    }

    pub(super) fn empty_recycle_bin(&mut self) {
        self.run_recycle_op("Recycle Bin emptied", |owner| {
            core_recycle::empty(Some(owner))
        });
    }

    fn run_recycle_op<F>(&self, done_msg: &'static str, work: F)
    where
        F: FnOnce(HWND) -> std::result::Result<OpOutcome, CoreError> + Send + 'static,
    {
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: Copy-engine and shell recycle operations run on a COM STA thread.
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let owner = HWND(hwnd as *mut c_void);
            let msg = match work(owner) {
                Ok(OpOutcome::Done) => Some(ts(done_msg).to_owned()),
                Ok(OpOutcome::Aborted) => Some(ts("Cancelled").to_owned()),
                Err(e) => Some(e.to_string()),
            };
            // A closed receiver only means the window is gone.
            let _ = tx.send(OpResult::Status { message: msg });
            if init.is_ok() {
                // SAFETY: Balances the successful CoInitializeEx above.
                unsafe { CoUninitialize() };
            }
            // SAFETY: Posting to our window from the worker thread.
            let _ = unsafe { PostMessageW(Some(owner), WM_OPDONE, WPARAM(0), LPARAM(0)) };
        });
    }

    /// Opens Windows Network Places in Explorer without leaving the current Luna folder.
    pub(super) fn open_network_folder(&mut self) {
        let wide = path::to_wide_z(recycle::NETWORK_SHELL);
        // SAFETY: `wide` is NUL-terminated; launches `shell:NetworkPlacesFolder` via ShellExecute.
        let r = unsafe {
            ShellExecuteW(
                Some(self.hwnd),
                w!("open"),
                PCWSTR(wide.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        if (r.0 as usize) <= 32 {
            self.flash =
                Some(CoreError::NetworkUnavailable(recycle::NETWORK_SHELL.into()).to_string());
            self.dirty_status = true;
            let _ = self.render();
        }
    }
}
