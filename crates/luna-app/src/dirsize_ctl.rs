//! Async background folder size calculation for Details view with `(path, modified)` cache
//! and immediate cancellation when navigating away.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};

use luna_core::search::folder_size;
use luna_core::{path, CancelToken, FileEntry};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub(super) const WM_DIRSIZE: u32 = super::WM_APP + 16;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const MAX_CACHE_ENTRIES: usize = 4096;

struct Done {
    gen: u64,
    full_lower: String,
    name_lower: String,
    modified: u64,
    bytes: u64,
}

pub(super) struct DirSizeState {
    cache: HashMap<(String, u64), u64>,
    pub current: HashMap<String, u64>,
    cancel: Option<CancelToken>,
    gen: u64,
    tx: Sender<Done>,
    rx: Receiver<Done>,
}

impl Default for DirSizeState {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            cache: HashMap::new(),
            current: HashMap::new(),
            cancel: None,
            gen: 0,
            tx,
            rx,
        }
    }
}

impl Drop for DirSizeState {
    fn drop(&mut self) {
        self.cancel_all();
    }
}

impl DirSizeState {
    pub fn cancel_all(&mut self) {
        if let Some(tok) = self.cancel.take() {
            tok.cancel();
        }
        self.gen = self.gen.wrapping_add(1);
    }

    /// Reads cached folder size for direct child `name` of the current folder (in bytes).
    #[cfg(test)]
    pub fn size_of(&self, name: &str) -> Option<u64> {
        self.current.get(&name.to_lowercase()).copied()
    }

    /// Cancels any previous scan, fills cache hits immediately, and queues uncached folders.
    pub fn schedule(&mut self, dir: &str, entries: &[FileEntry], hwnd: HWND) {
        self.cancel_all();
        self.current.clear();
        if dir.is_empty()
            || dir == crate::home::HOME
            || dir == crate::recycle::RECYCLE_BIN
            || dir.starts_with(super::tag_ctl::TAG_PREFIX)
            || dir.starts_with("\\\\")
        {
            return;
        }
        let mut todo = Vec::new();
        for e in entries {
            if !e.is_dir || (e.attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                continue;
            }
            let full = path::join(dir, &e.name);
            let full_lower = full.to_lowercase();
            let name_lower = e.name.to_lowercase();
            if let Some(&bytes) = self.cache.get(&(full_lower.clone(), e.modified)) {
                self.current.insert(name_lower, bytes);
            } else {
                todo.push((name_lower, full, full_lower, e.modified));
            }
        }
        if todo.is_empty() {
            return;
        }
        let token = CancelToken::default();
        self.cancel = Some(token.clone());
        let (gen, tx, hwnd_raw) = (self.gen, self.tx.clone(), hwnd.0 as usize);
        std::thread::spawn(move || {
            for (name_lower, full, full_lower, modified) in todo {
                if token.is_cancelled() {
                    break;
                }
                if let Ok(tally) = folder_size(&full, &token, |_| {}) {
                    if token.is_cancelled() {
                        break;
                    }
                    let _ = tx.send(Done {
                        gen,
                        full_lower,
                        name_lower,
                        modified,
                        bytes: tally.bytes,
                    });
                    // SAFETY: Posts notification to our own main window handle from worker.
                    let _ = unsafe {
                        PostMessageW(
                            Some(HWND(hwnd_raw as *mut c_void)),
                            WM_DIRSIZE,
                            WPARAM(0),
                            LPARAM(0),
                        )
                    };
                }
            }
        });
    }

    /// Applies completed folder-size counts and returns matching child names (lowercase).
    pub fn drain(&mut self) -> HashSet<String> {
        let mut names = HashSet::new();
        while let Ok(d) = self.rx.try_recv() {
            if d.gen != self.gen {
                continue;
            }
            if self.cache.len() >= MAX_CACHE_ENTRIES {
                self.cache.clear();
            }
            self.cache.insert((d.full_lower, d.modified), d.bytes);
            self.current.insert(d.name_lower.clone(), d.bytes);
            names.insert(d.name_lower);
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::DirSizeState;
    use luna_core::FileEntry;
    use std::fs;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::HWND;

    #[test]
    fn computes_caches_invalidates_and_cancels_folder_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("alpha");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("data.bin"), [7u8; 256]).unwrap();

        let entries = vec![FileEntry {
            name: "alpha".into(),
            size: 0,
            modified: 100,
            created: 100,
            attrs: 0x10,
            is_dir: true,
        }];
        let mut state = DirSizeState::default();
        let dir_str = dir.path().to_string_lossy().into_owned();
        state.schedule(&dir_str, &entries, HWND::default());

        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && state.size_of("ALPHA").is_none() {
            let _ = state.drain();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(state.size_of("alpha"), Some(256));

        // Same `(path, modified)` hits cache synchronously.
        state.schedule(&dir_str, &entries, HWND::default());
        assert_eq!(state.size_of("alpha"), Some(256));

        // Bumping `modified` invalidates the cached size and reschedules.
        let bumped = vec![FileEntry {
            modified: 200,
            ..entries[0].clone()
        }];
        state.schedule(&dir_str, &bumped, HWND::default());
        assert_eq!(state.size_of("alpha"), None);
        state.cancel_all();
    }
}
