//! Current folder state. Listing runs on a worker thread; results are tagged with a generation
//! so stale batches from a folder the user already left are dropped.

use std::sync::mpsc::{channel, Receiver, Sender};

use luna_core::search::search_tree;
use luna_core::sort::{sort_entries, SortKey};
use luna_core::zip_vfs::{list_dir, split_zip_path};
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
            let result = if let Some((zip_path, inner)) = split_zip_path(&path) {
                list_dir(&zip_path, &inner).map(|entries| {
                    send(Payload::Batch(entries, true));
                })
            } else {
                stream_dir(&path, BATCH, &token, |batch, done| {
                    send(Payload::Batch(batch, done))
                })
            };
            if let Err(e) = result {
                if !token.is_cancelled() {
                    send(Payload::Error(e));
                }
            }
        });
    }

    /// Shows a virtual page (Home or Recycle Bin): clears entries and sets `state`.
    pub fn show_virtual(&mut self, marker: &str, state: LoadState) {
        if let Some(old) = self.cancel.take() {
            old.cancel();
        }
        self.generation += 1;
        self.staging = None;
        self.path = marker.to_owned();
        self.searching = None;
        self.entries.clear();
        self.all.clear();
        self.filter.clear();
        self.state = state;
    }

    /// Shows the virtual Home page: no listing, nothing selected.
    pub fn show_home(&mut self, home: &str) {
        self.show_virtual(home, LoadState::Ready);
    }

    /// Shows an already-populated virtual list (e.g. a color tag filter).
    pub fn show_virtual_entries(&mut self, marker: &str, entries: Vec<FileEntry>) {
        self.show_virtual(marker, LoadState::Ready);
        self.all = entries;
        self.resort();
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
#[path = "model_tests.rs"]
mod tests;
