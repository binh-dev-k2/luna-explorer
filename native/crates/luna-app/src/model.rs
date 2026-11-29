//! Current folder state. Listing runs on a worker thread; results are tagged with a generation
//! so stale batches from a folder the user already left are dropped.

use std::sync::mpsc::{channel, Receiver, Sender};

use luna_core::search::search_tree;
use luna_core::sort::{sort_entries, SortKey};
use luna_core::{stream_dir, CancelToken, CoreError, FileEntry};

const BATCH: usize = 1024;
/// Recursive search stops after this many matches.
pub const SEARCH_MAX: usize = 5000;

#[derive(Clone, Debug, PartialEq)]
pub enum LoadState {
    Loading,
    Ready,
    Failed(String),
}

enum Payload {
    Batch(Vec<FileEntry>, bool),
    Error(CoreError),
}

struct Event {
    generation: u64,
    payload: Payload,
}

pub struct DirModel {
    pub path: String,
    /// Visible entries: `all` filtered by `filter`, in sort order.
    pub entries: Vec<FileEntry>,
    /// Every listed entry (after the hidden-file rule), in sort order.
    all: Vec<FileEntry>,
    /// Case-insensitive name filter from the search box (empty = no filter).
    filter: String,
    pub state: LoadState,
    pub sort: SortKey,
    pub descending: bool,
    generation: u64,
    cancel: Option<CancelToken>,
    /// Background re-list in progress: results collect here and replace `all` when complete,
    /// so the visible list never empties or flickers.
    staging: Option<Vec<FileEntry>>,
    /// Query of a recursive search shown instead of the folder listing.
    pub searching: Option<String>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
}

impl DirModel {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            path: String::new(),
            entries: Vec::new(),
            all: Vec::new(),
            filter: String::new(),
            state: LoadState::Ready,
            sort: SortKey::Name,
            descending: false,
            generation: 0,
            cancel: None,
            staging: None,
            searching: None,
            tx,
            rx,
        }
    }

    /// Starts listing `path`, cancelling any listing still running. `notify` wakes the UI thread.
    pub fn open<N>(&mut self, path: String, notify: N)
    where
        N: Fn() + Send + 'static,
    {
        self.path = path.clone();
        self.entries.clear();
        self.all.clear();
        self.filter.clear();
        self.searching = None;
        self.state = LoadState::Loading;
        self.spawn_listing(path, notify);
    }

    /// Replaces the listing with a recursive search below the current folder.
    pub fn search<N>(&mut self, query: &str, notify: N)
    where
        N: Fn() + Send + 'static,
    {
        self.entries.clear();
        self.all.clear();
        self.staging = None;
        self.filter.clear();
        self.searching = Some(query.to_owned());
        self.state = LoadState::Loading;
        if let Some(old) = self.cancel.take() {
            old.cancel();
        }
        self.generation += 1;
        let token = CancelToken::default();
        self.cancel = Some(token.clone());
        let (tx, generation) = (self.tx.clone(), self.generation);
        let (root, query) = (self.path.clone(), query.to_owned());
        let hidden = crate::display::opts().hidden;
        std::thread::spawn(move || {
            let send = |payload| {
                // A closed channel only means the window is gone.
                let _ = tx.send(Event {
                    generation,
                    payload,
                });
                notify();
            };
            let result = search_tree(&root, &query, hidden, SEARCH_MAX, &token, |batch, done| {
                send(Payload::Batch(batch, done))
            });
            if let Err(e) = result {
                if !token.is_cancelled() {
                    send(Payload::Error(e));
                }
            }
        });
    }

    /// Re-lists the current folder in the background, keeping entries, filter and sort on
    /// screen until the new listing is complete (folder watcher refreshes).
    pub fn refresh<N>(&mut self, notify: N)
    where
        N: Fn() + Send + 'static,
    {
        if self.state == LoadState::Loading || self.searching.is_some() {
            // A full listing is on its way, or search results are shown (not a listing).
            return;
        }
        self.staging = Some(Vec::new());
        self.spawn_listing(self.path.clone(), notify);
    }

    /// `true` while a listing or background refresh is running.
    pub fn is_busy(&self) -> bool {
        self.state == LoadState::Loading || self.staging.is_some()
    }

    fn spawn_listing<N>(&mut self, path: String, notify: N)
    where
        N: Fn() + Send + 'static,
    {
        if let Some(old) = self.cancel.take() {
            old.cancel();
        }
        self.generation += 1;
        let token = CancelToken::default();
        self.cancel = Some(token.clone());
        let tx = self.tx.clone();
        let generation = self.generation;
        std::thread::spawn(move || {
            let send = |payload| {
                // A closed channel only means the window is gone; nothing left to update.
                let _ = tx.send(Event {
                    generation,
                    payload,
                });
                notify();
            };
            let result = stream_dir(&path, BATCH, &token, |batch, done| {
                send(Payload::Batch(batch, done))
            });
            if let Err(e) = result {
                if !token.is_cancelled() {
                    send(Payload::Error(e));
                }
            }
        });
    }

    /// Shows the virtual Home page: no listing, nothing selected.
    pub fn show_home(&mut self, home: &str) {
        if let Some(old) = self.cancel.take() {
            old.cancel();
        }
        self.generation += 1;
        self.staging = None;
        self.path = home.to_owned();
        self.searching = None;
        self.entries.clear();
        self.all.clear();
        self.filter.clear();
        self.state = LoadState::Ready;
    }

    /// Applies pending worker results. Returns `true` when the entry list changed.
    pub fn drain(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            if ev.generation != self.generation {
                continue;
            }
            changed = true;
            match ev.payload {
                Payload::Batch(batch, done) => self.apply_batch(batch, done),
                Payload::Error(e) => {
                    self.staging = None;
                    self.state = LoadState::Failed(e.to_string());
                }
            }
        }
        changed
    }

    fn apply_batch(&mut self, batch: Vec<FileEntry>, done: bool) {
        if let Some(staging) = self.staging.as_mut() {
            staging.extend(batch);
            if done {
                let show_hidden = crate::display::opts().hidden;
                let mut fresh = self.staging.take().unwrap_or_default();
                fresh.retain(|e| show_hidden || !e.is_hidden());
                self.all = fresh;
                self.resort();
                self.state = LoadState::Ready;
                self.cancel = None;
            }
            return;
        }
        let first = self.all.is_empty();
        let show_hidden = crate::display::opts().hidden;
        let start = self.all.len();
        self.all
            .extend(batch.into_iter().filter(|e| show_hidden || !e.is_hidden()));
        // Sort the first screenful immediately and everything once complete; intermediate
        // batches are appended to keep huge folders responsive.
        if first || done {
            self.resort();
        } else {
            let needle = self.filter.to_lowercase();
            let added = self.all[start..]
                .iter()
                .filter(|e| matches(e, &needle))
                .cloned();
            self.entries.extend(added);
        }
        if done {
            self.state = LoadState::Ready;
            self.cancel = None;
        }
    }

    pub fn resort(&mut self) {
        sort_entries(&mut self.all, self.sort, self.descending);
        self.refilter();
    }

    /// Sets the search filter and recomputes the visible entries.
    pub fn set_filter(&mut self, query: &str) {
        self.filter = query.to_owned();
        self.refilter();
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Entries listed before filtering.
    pub fn total(&self) -> usize {
        self.all.len()
    }

    fn refilter(&mut self) {
        let needle = self.filter.to_lowercase();
        self.entries = self
            .all
            .iter()
            .filter(|e| matches(e, &needle))
            .cloned()
            .collect();
    }

    /// Clicking the same column flips direction; another column sorts ascending.
    pub fn set_sort(&mut self, key: SortKey) {
        if self.sort == key {
            self.descending = !self.descending;
        } else {
            self.sort = key;
            self.descending = false;
        }
        self.resort();
    }

    /// First entry after `from` whose name starts with `prefix` (wrapping), for type-to-select.
    pub fn find_prefix(&self, prefix: &str, from: usize) -> Option<usize> {
        let prefix = prefix.to_lowercase();
        let n = self.entries.len();
        (1..=n)
            .map(|k| (from + k) % n.max(1))
            .find(|&i| self.entries[i].name.to_lowercase().starts_with(&prefix))
    }
}

/// Name contains `needle` (already lowercase); an empty needle matches everything.
fn matches(e: &FileEntry, needle: &str) -> bool {
    needle.is_empty() || e.name.to_lowercase().contains(needle)
}

#[cfg(test)]
mod tests {
    use super::{DirModel, LoadState};
    use std::time::{Duration, Instant};

    fn wait_ready(m: &mut DirModel) {
        let start = Instant::now();
        while m.state == LoadState::Loading {
            m.drain();
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "listing timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn refresh_keeps_entries_and_filter_until_complete() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("apple.txt"), b"x").unwrap();
        std::fs::write(dir.path().join("pear.txt"), b"x").unwrap();
        let mut m = DirModel::new();
        m.open(dir.path().to_string_lossy().into_owned(), || {});
        wait_ready(&mut m);
        m.set_filter("app");
        std::fs::write(dir.path().join("apricot.txt"), b"x").unwrap();
        std::fs::write(dir.path().join("application.txt"), b"x").unwrap();
        m.refresh(|| {});
        assert!(m.is_busy());
        assert_eq!(
            m.entries.len(),
            1,
            "old entries stay visible while refreshing"
        );
        let start = Instant::now();
        while m.is_busy() {
            m.drain();
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "refresh timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let names: Vec<&str> = m.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["apple.txt", "application.txt"], "filter kept");
        assert_eq!(m.total(), 4);
    }

    #[test]
    fn lists_sorts_and_drops_stale_generations() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b10.txt", "b2.txt", "a.txt"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        std::fs::create_dir(dir.path().join("zdir")).unwrap();
        let other = tempfile::tempdir().unwrap();
        let mut m = DirModel::new();
        m.open(other.path().to_string_lossy().into_owned(), || {});
        m.open(dir.path().to_string_lossy().into_owned(), || {});
        wait_ready(&mut m);
        let names: Vec<&str> = m.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["zdir", "a.txt", "b2.txt", "b10.txt"]);
        assert_eq!(m.find_prefix("b", 0), Some(2));
        assert_eq!(m.find_prefix("Z", 3), Some(0));
        m.set_filter("B1");
        assert_eq!(m.entries.len(), 1);
        assert_eq!((m.entries[0].name.as_str(), m.total()), ("b10.txt", 4));
        m.set_filter("");
        assert_eq!(m.entries.len(), 4);
        m.set_sort(luna_core::sort::SortKey::Name);
        assert!(m.descending);
        assert_eq!(m.entries[1].name, "b10.txt");
    }

    #[test]
    fn reports_errors_for_missing_folders() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = DirModel::new();
        m.open(
            dir.path().join("missing").to_string_lossy().into_owned(),
            || {},
        );
        wait_ready(&mut m);
        assert!(matches!(m.state, LoadState::Failed(ref msg) if msg.starts_with("Not found")));
    }
}
