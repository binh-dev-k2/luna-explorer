//! Current folder state. Listing and sorting run on a worker thread; results are tagged with a
//! generation so stale batches from a folder the user already left are dropped.

#[path = "model_worker.rs"]
mod worker;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use luna_core::sort::{sort_entries, SortKey};
use luna_core::{CancelToken, CoreError, FileEntry};

/// Recursive search stops after this many matches.
pub const SEARCH_MAX: usize = 5000;

#[derive(Clone, Debug, PartialEq)]
pub enum LoadState {
    Loading,
    Ready,
    Failed(String),
}

pub(super) enum Payload {
    First {
        entries: Vec<FileEntry>,
        sort: SortKey,
        descending: bool,
    },
    Complete {
        entries: Vec<FileEntry>,
        sort: SortKey,
        descending: bool,
    },
    SearchBatch(Vec<FileEntry>, bool),
    Error(CoreError),
}

pub(super) struct Event {
    pub generation: u64,
    pub payload: Payload,
}

pub struct DirModel {
    pub path: String,
    /// Visible entries: `all` (when filtered) or the full sorted listing.
    pub entries: Vec<FileEntry>,
    /// Full sorted listing kept only while `filter` is non-empty (avoids cloning 100k entries).
    all: Option<Vec<FileEntry>>,
    /// Case-insensitive name filter from the search box (empty = no filter).
    filter: String,
    pub state: LoadState,
    pub sort: SortKey,
    pub descending: bool,
    generation: u64,
    cancel: Option<CancelToken>,
    /// Background re-list in progress: keeps visible entries on screen until `Complete`.
    refreshing: bool,
    wake_pending: Arc<AtomicBool>,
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
            all: None,
            filter: String::new(),
            state: LoadState::Ready,
            sort: SortKey::Name,
            descending: false,
            generation: 0,
            cancel: None,
            refreshing: false,
            wake_pending: Arc::new(AtomicBool::new(false)),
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
        self.all = None;
        self.filter.clear();
        self.searching = None;
        self.refreshing = false;
        self.state = LoadState::Loading;
        self.spawn_listing(path, notify);
    }

    /// Replaces the listing with a recursive search below the current folder.
    pub fn search<N>(&mut self, query: &str, notify: N)
    where
        N: Fn() + Send + 'static,
    {
        self.entries.clear();
        self.all = None;
        self.refreshing = false;
        self.filter.clear();
        self.searching = Some(query.to_owned());
        self.state = LoadState::Loading;
        if let Some(old) = self.cancel.take() {
            old.cancel();
        }
        self.generation += 1;
        let token = CancelToken::default();
        self.cancel = Some(token.clone());
        worker::spawn_search(
            self.path.clone(),
            query.to_owned(),
            crate::display::opts().hidden,
            self.generation,
            token,
            self.tx.clone(),
            notify,
        );
    }

    /// Re-lists the current folder in the background, keeping entries, filter and sort on
    /// screen until the new listing is complete (folder watcher refreshes).
    pub fn refresh<N>(&mut self, notify: N)
    where
        N: Fn() + Send + 'static,
    {
        if self.state == LoadState::Loading || self.refreshing || self.searching.is_some() {
            return;
        }
        self.refreshing = true;
        self.spawn_listing(self.path.clone(), notify);
    }

    /// `true` while a listing or background refresh is running.
    pub fn is_busy(&self) -> bool {
        self.state == LoadState::Loading || self.refreshing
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
        worker::spawn_list(worker::ListJob {
            path,
            generation: self.generation,
            token,
            tx: self.tx.clone(),
            wake: Arc::clone(&self.wake_pending),
            sort: self.sort,
            descending: self.descending,
            show_hidden: crate::display::opts().hidden,
            is_refresh: self.refreshing,
            notify,
        });
    }

    /// Shows a virtual page (Home or Recycle Bin): clears entries and sets `state`.
    pub fn show_virtual(&mut self, marker: &str, state: LoadState) {
        if let Some(old) = self.cancel.take() {
            old.cancel();
        }
        self.generation += 1;
        self.refreshing = false;
        self.path = marker.to_owned();
        self.searching = None;
        self.entries.clear();
        self.all = None;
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
        self.entries = entries;
        self.resort();
    }

    /// Applies pending worker results. Returns `true` when the entry list changed.
    pub fn drain(&mut self) -> bool {
        self.wake_pending.store(false, Ordering::Release);
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            if ev.generation != self.generation {
                continue;
            }
            changed = true;
            match ev.payload {
                Payload::First {
                    entries,
                    sort,
                    descending,
                } if !self.refreshing => {
                    self.apply_sorted_listing(entries, sort, descending);
                }
                Payload::Complete {
                    entries,
                    sort,
                    descending,
                } => {
                    self.refreshing = false;
                    self.state = LoadState::Ready;
                    self.cancel = None;
                    self.apply_sorted_listing(entries, sort, descending);
                }
                Payload::SearchBatch(batch, done) => self.apply_search_batch(batch, done),
                Payload::Error(e) => {
                    self.refreshing = false;
                    self.state = LoadState::Failed(e.to_string());
                }
                _ => {}
            }
        }
        changed
    }

    fn apply_sorted_listing(
        &mut self,
        mut entries: Vec<FileEntry>,
        sort: SortKey,
        descending: bool,
    ) {
        if sort != self.sort || descending != self.descending {
            sort_entries(&mut entries, self.sort, self.descending);
        }
        if self.filter.is_empty() {
            self.all = None;
            self.entries = entries;
        } else {
            self.all = Some(entries);
            self.refilter();
        }
    }

    fn apply_search_batch(&mut self, batch: Vec<FileEntry>, done: bool) {
        let show_hidden = crate::display::opts().hidden;
        let filtered: Vec<FileEntry> = batch
            .into_iter()
            .filter(|e| show_hidden || !e.is_hidden())
            .collect();
        if let Some(all) = self.all.as_mut() {
            all.extend(filtered);
        } else {
            self.entries.extend(filtered);
        }
        if done {
            self.resort();
            self.state = LoadState::Ready;
            self.cancel = None;
        }
    }

    pub fn resort(&mut self) {
        if let Some(all) = self.all.as_mut() {
            sort_entries(all, self.sort, self.descending);
            self.refilter();
        } else {
            sort_entries(&mut self.entries, self.sort, self.descending);
        }
    }

    /// Sets the search filter and recomputes the visible entries.
    pub fn set_filter(&mut self, query: &str) {
        self.filter = query.to_owned();
        if self.filter.is_empty() {
            if let Some(full) = self.all.take() {
                self.entries = full;
            }
            return;
        }
        if self.all.is_none() {
            self.all = Some(std::mem::take(&mut self.entries));
        }
        self.refilter();
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Entries listed before filtering.
    pub fn total(&self) -> usize {
        self.all.as_ref().map_or(self.entries.len(), Vec::len)
    }

    fn refilter(&mut self) {
        let needle = self.filter.to_lowercase();
        let Some(all) = self.all.as_ref() else {
            return;
        };
        self.entries = all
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
