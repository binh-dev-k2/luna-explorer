//! Wiring between painting (which records missing thumbnails) and the background worker.

use super::*;
use crate::thumb_store::key_path;
use luna_core::thumbs::{Outcome, ThumbWorker};
use std::collections::HashSet;

/// Posted by the thumbnail worker when results are queued.
pub(super) const WM_THUMBS: u32 = WM_APP + 8;

pub(super) struct Thumbs {
    worker: ThumbWorker,
    rx: Receiver<(String, Outcome)>,
}

impl Thumbs {
    pub fn new(hwnd: HWND) -> Self {
        let h = hwnd.0 as usize;
        // Thumbnail handlers run in a helper copy of this exe (falls back to in-process).
        let helper = std::env::current_exe().ok();
        let (worker, rx) = ThumbWorker::start(helper, move || {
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
        Self { worker, rx }
    }
}

impl App {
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

    /// `WM_THUMBS`: store results and repaint the rows that can now show them.
    pub(super) fn on_thumbs(&mut self) -> Result<()> {
        if self.is_recycle() {
            return Ok(());
        }
        let mut names = HashSet::new();
        let dir = self.model.path.clone();
        while let Ok((key, outcome)) = self.thumbs.rx.try_recv() {
            let path = key_path(&key).to_owned();
            if self.icons.thumbs.arrive(key, outcome) {
                if let Some(name) = name_in(&dir, &path) {
                    names.insert(name.to_owned());
                }
            }
        }
        if names.is_empty() {
            return Ok(());
        }
        let rows: Vec<usize> = self
            .model
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| names.contains(&e.name))
            .map(|(i, _)| i)
            .collect();
        self.repaint_rows(&rows)?;
        self.render()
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
