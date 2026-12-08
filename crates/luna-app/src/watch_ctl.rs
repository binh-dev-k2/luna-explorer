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
                self.schedule_git_watch_refresh();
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

    /// Refreshes active/split/parked views on WSL or network paths (treating mapped drives & UNC
    /// identically) when file operations complete without OS directory change notifications.
    pub(super) fn refresh_non_notifying_dirs(&mut self, affected_dirs: &[String]) {
        let targets: Vec<String> = affected_dirs
            .iter()
            .filter(|d| luna_core::netdrive::is_non_notifying_path(d))
            .map(|d| luna_core::netdrive::canonical_unc_path(d))
            .collect();
        let matches = |p: &str| -> bool {
            luna_core::netdrive::is_non_notifying_path(p) && {
                let c = luna_core::netdrive::canonical_unc_path(p);
                targets.is_empty() || targets.contains(&c)
            }
        };
        if matches(&self.model.path) {
            self.refresh_in_place();
        }
        let notify = self.listing_notify();
        if let Some(other) = self.split_other.as_mut() {
            if matches(other.path()) {
                other.refresh(notify);
            }
        }
        for (i, slot) in self.tabs.iter_mut().enumerate() {
            if i == self.active_tab {
                continue;
            }
            if let Some(tab) = slot.as_mut() {
                if matches(tab.path()) && !tab.is_lazy() {
                    tab.mark_stale();
                }
            }
        }
    }
}

pub(super) fn collect_affected_dirs(
    changes: &[luna_core::ops_track::Change],
    out: &mut Vec<String>,
) {
    use luna_core::ops_track::Change;
    let mut push_parent = |p: &str| {
        if let Some(dir) = luna_core::path::parent(p) {
            if !dir.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(&dir)) {
                out.push(dir);
            }
        }
    };
    for c in changes {
        match c {
            Change::Renamed { from, to } | Change::Moved { from, to } => {
                push_parent(from);
                push_parent(to);
            }
            Change::Copied { to } => push_parent(to),
            Change::Recycled { from, .. } => push_parent(from),
            Change::Created { path } => push_parent(path),
        }
    }
}
