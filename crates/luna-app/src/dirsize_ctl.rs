//! Async background folder size calculation for Details view with `(path, modified)` cache
//! and immediate cancellation when navigating away.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use luna_core::search::folder_size;
use luna_core::{path, settings, CancelToken, FileEntry};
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
    cache: HashMap<(String, u64), (u64, u64)>,
    next_seq: u64,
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
            next_seq: 0,
            current: HashMap::new(),
            cancel: None,
            gen: 0,
            tx,
            rx,
        }
    }
}

pub fn cache_path() -> Option<PathBuf> {
    settings::data_dir().map(|d| d.join("dirsizes.cache"))
}

impl Drop for DirSizeState {
    fn drop(&mut self) {
        self.cancel_all();
    }
}

impl DirSizeState {
    pub fn load_default() -> Self {
        let mut st = Self::default();
        if let Some(p) = cache_path() {
            st.load_from(&p);
        }
        st
    }

    pub fn load_from(&mut self, path: &Path) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            let mut it = line.splitn(4, '|');
            let (Some(seq_s), Some(mod_s), Some(bytes_s), Some(full)) =
                (it.next(), it.next(), it.next(), it.next())
            else {
                continue;
            };
            let (Ok(seq), Ok(modified), Ok(bytes)) = (
                seq_s.parse::<u64>(),
                mod_s.parse::<u64>(),
                bytes_s.parse::<u64>(),
            ) else {
                continue;
            };
            self.next_seq = self.next_seq.max(seq + 1);
            self.cache.insert((full.to_owned(), modified), (bytes, seq));
        }
        self.evict_if_full();
    }

    pub fn save_default(&self) {
        if let Some(p) = cache_path() {
            let _ = self.save_to(&p);
        }
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut out = String::new();
        for ((full, modified), (bytes, seq)) in &self.cache {
            out.push_str(&format!("{seq}|{modified}|{bytes}|{full}\n"));
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, out)?;
        std::fs::rename(tmp, path)
    }

    fn evict_if_full(&mut self) {
        while self.cache.len() > MAX_CACHE_ENTRIES {
            let oldest = self
                .cache
                .iter()
                .min_by_key(|(_, (_, seq))| *seq)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    self.cache.remove(&k);
                }
                None => break,
            }
        }
    }

    pub fn cancel_and_clear_current(&mut self) {
        self.cancel_all();
        self.current.clear();
    }

    pub fn clear_cache(&mut self) {
        self.cancel_all();
        self.cache.clear();
        self.current.clear();
        if let Some(p) = cache_path() {
            let _ = std::fs::remove_file(p);
        }
    }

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
            if let Some(entry) = self.cache.get_mut(&(full_lower.clone(), e.modified)) {
                let bytes = entry.0;
                entry.1 = self.next_seq;
                self.next_seq += 1;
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
            let key = (d.full_lower, d.modified);
            let seq = self.next_seq;
            self.next_seq += 1;
            self.cache.insert(key, (d.bytes, seq));
            self.evict_if_full();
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

    #[test]
    fn persists_and_clears_dirsize_disk_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("dirsizes.cache");
        let mut st = DirSizeState::default();
        st.cache.insert((r"d:\tmp\a".into(), 55), (4096, 1));
        st.save_to(&file).unwrap();

        let mut loaded = DirSizeState::default();
        loaded.load_from(&file);
        assert_eq!(
            loaded.cache.get(&(r"d:\tmp\a".into(), 55)).map(|x| x.0),
            Some(4096)
        );
        loaded.clear_cache();
        assert!(loaded.cache.is_empty());
    }
}
