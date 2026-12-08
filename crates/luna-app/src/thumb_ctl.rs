//! Wiring between painting (which records missing thumbnails) and the background worker.

use super::*;
use crate::thumb_store::key_path;
use luna_core::thumb_cache::{self, ThumbDiskConfig};
use luna_core::thumbs::{Outcome, ThumbWorker};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Posted by the thumbnail worker when results are queued.
pub(super) const WM_THUMBS: u32 = WM_APP + 8;

pub(super) struct Thumbs {
    worker: ThumbWorker,
    rx: Receiver<(String, Outcome)>,
    disk: Arc<ThumbDiskConfig>,
    pub disk_bytes: u64,
}

impl Thumbs {
    pub fn new(hwnd: HWND) -> Self {
        let h = hwnd.0 as usize;
        let opts = crate::display::opts();
        let disk = Arc::new(ThumbDiskConfig::new(
            opts.thumb_disk_cache,
            u64::from(opts.thumb_cache_limit_mb) * 1024 * 1024,
            opts.pdf_internet_thumbs,
        ));
        // Thumbnail handlers run in a helper copy of this exe (falls back to in-process).
        let helper = std::env::current_exe().ok();
        let (worker, rx) = ThumbWorker::start_with_config(helper, disk.clone(), move || {
            // SAFETY: Posting to our window from the worker; a destroyed window drops it.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(h as *mut c_void)),
                    WM_THUMBS,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
        Self {
            worker,
            rx,
            disk,
            disk_bytes: 0,
        }
    }

    pub fn refresh_disk_bytes(&mut self) {
        self.disk_bytes = thumb_cache::default_dir()
            .as_deref()
            .map_or(0, |d| self.disk.ensure_tracked(d));
    }

    pub fn sync_disk_config(&self, enabled: bool, limit_mb: u16, pdf_internet: bool) {
        self.disk.enabled.store(enabled, Ordering::Relaxed);
        self.disk
            .max_bytes
            .store(u64::from(limit_mb) * 1024 * 1024, Ordering::Relaxed);
        self.disk
            .pdf_internet_thumbs
            .store(pdf_internet, Ordering::Relaxed);
    }
}

impl App {
    pub(super) fn clear_disk_thumb_cache(&mut self) {
        self.clear_thumb_queue();
        self.icons.thumbs.clear();
        if let Some(dir) = thumb_cache::default_dir() {
            let _ = thumb_cache::clear_dir(&dir);
        }
        self.thumbs.disk.set_tracked(0);
        self.thumbs.disk_bytes = 0;
        self.scene.force_thumb_repaint();
    }
    /// After a frame: hand the images painting asked for to the worker.
    pub(super) fn send_thumb_requests(&self) {
        let wants = self.icons.thumbs.take_wants();
        if !wants.is_empty() {
            self.thumbs.worker.request(wants);
        }
    }

    /// The folder changed: stop working on the old one.
    pub(super) fn clear_thumb_queue(&self) {
        self.thumbs.worker.clear();
        self.icons.thumbs.forget_pending();
    }

    pub(super) fn worker_retain(&self, keep: HashSet<String>) {
        self.thumbs.worker.retain_keys(keep);
    }

    /// `WM_THUMBS`: store results and repaint the rows that can now show them.
    pub(super) fn on_thumbs(&mut self) -> Result<()> {
        if self.is_recycle() {
            return Ok(());
        }
        let mut names = HashSet::new();
        let mut arrived = 0usize;
        let dir = self.model.path.clone();
        while let Ok((key, outcome)) = self.thumbs.rx.try_recv() {
            let path = key_path(&key).to_owned();
            if self.icons.thumbs.arrive(key, outcome) {
                arrived += 1;
                if let Some(name) = name_in(&dir, &path) {
                    names.insert(name.to_owned());
                }
            }
        }
        crate::perf::record_thumbs(arrived);
        if names.is_empty() {
            return Ok(());
        }
        let rows: Vec<usize> = if !self.is_columns_view()
            && !self.is_home()
            && self.view2.group_by == luna_core::group::GroupBy::None
        {
            let valid = self.scene.valid_rows();
            let cols = if self.view == crate::layout::View::Grid {
                self.grid().cols.max(1)
            } else {
                1
            };
            let len = self.model.entries.len();
            let end = valid.end.saturating_mul(cols).min(len);
            let start = valid.start.saturating_mul(cols).min(end);
            (start..end)
                .filter(|&i| names.contains(&self.model.entries[i].name))
                .collect()
        } else {
            self.model
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| names.contains(&e.name))
                .map(|(i, _)| i)
                .collect()
        };
        if rows.is_empty() {
            return Ok(());
        }
        self.queue_row_repaint(&rows);
        Ok(())
    }
}

/// Name of `path` when it sits directly in `dir`.
fn name_in<'a>(dir: &str, path: &'a str) -> Option<&'a str> {
    let rest = path.get(dir.len()..)?;
    if !path[..dir.len()].eq_ignore_ascii_case(dir) {
        return None;
    }
    let name = rest.strip_prefix('\\').unwrap_or(rest);
    (!name.is_empty() && !name.contains('\\')).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::name_in;

    #[test]
    fn names_only_for_direct_children() {
        assert_eq!(name_in(r"C:\a", r"C:\a\b.png"), Some("b.png"));
        assert_eq!(name_in(r"C:\", r"C:\b.png"), Some("b.png"));
        assert_eq!(name_in(r"C:\a", r"C:\a\x\b.png"), None);
        assert_eq!(name_in(r"C:\a", r"D:\a\b.png"), None);
    }
}
