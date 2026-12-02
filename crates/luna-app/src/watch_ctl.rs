//! Live folders: every folder on screen (both panes in split view) has a change watcher, and
//! changes made by other apps refresh it in place without losing scroll, selection or search.

use super::*;
use luna_core::watch::DirWatcher;

/// Posted by watcher threads; the changed paths wait in `Watching::rx`.
pub(super) const WM_DIRCHANGED: u32 = WM_APP + 7;

pub(super) struct Watching {
    /// Watched folders; `None` where watching is not possible (some network shares).
    list: Vec<(String, Option<DirWatcher>)>,
    tx: Sender<String>,
    rx: Receiver<String>,
}

impl Watching {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            list: Vec::new(),
            tx,
            rx,
        }
    }
}

impl App {
    /// Starts/stops watchers so exactly the visible folders are watched. Cheap when unchanged.
    pub(super) fn sync_watchers(&mut self) {
        self.sync_recycle_watcher();
        let mut want = vec![self.model.path.clone()];
        if self.scene.split {
            want.extend(self.split_other.as_ref().map(|o| o.path().to_owned()));
        }
        want.retain(|p| {
            !p.is_empty()
                && p != HOME
                && p != crate::recycle::RECYCLE_BIN
                && !p.starts_with(luna_core::tags::TAG_PREFIX)
        });
        self.watch
            .list
            .retain(|(p, _)| want.iter().any(|w| w.eq_ignore_ascii_case(p)));
        for path in want {
            if self
                .watch
                .list
                .iter()
                .any(|(p, _)| p.eq_ignore_ascii_case(&path))
            {
                continue;
            }
            let (tx, hwnd, changed) = (self.watch.tx.clone(), self.hwnd.0 as usize, path.clone());
            let watcher = DirWatcher::start(&path, move || {
                // A closed channel only means the window is gone.
                let _ = tx.send(changed.clone());
                // SAFETY: Posting to our window from the watcher thread.
                let _ = unsafe {
                    PostMessageW(
                        Some(HWND(hwnd as *mut c_void)),
                        WM_DIRCHANGED,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            })
            .ok();
            self.watch.list.push((path, watcher));
        }
    }

    /// Refreshes the panes whose folders changed.
    pub(super) fn on_dir_changed(&mut self) {
        let mut changed: Vec<String> = self.watch.rx.try_iter().collect();
        changed.dedup();
        for path in changed {
            let notify = self.listing_notify();
            if path.eq_ignore_ascii_case(&self.model.path) {
                self.refresh_in_place();
            } else if let Some(other) = self
                .split_other
                .as_mut()
                .filter(|o| o.path().eq_ignore_ascii_case(&path))
            {
                other.refresh(notify);
            }
        }
    }

    /// Re-lists the focused folder in the background, keeping what is on screen until the new
    /// listing lands; selection and focus follow names, the scroll position stays put.
    fn refresh_in_place(&mut self) {
        if self.is_home() {
            return;
        }
        if self.is_recycle() {
            self.on_recycle_changed();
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
        self.model.refresh(self.listing_notify());
    }
}
