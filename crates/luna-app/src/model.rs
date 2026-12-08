//! Current folder state. Listing and sorting run on a worker thread; results are tagged with a
//! generation so stale batches from a folder the user already left are dropped.

#[path = "model_filter.rs"]
mod filter_ext;
#[path = "model_search.rs"]
mod search_ext;
#[path = "model_worker.rs"]
mod worker;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use luna_core::file_category::{CategoryStats, FilterSpec};
use luna_core::search_query::SearchScope;
use luna_core::sort::{precompute_sort_ranks, sort_entries, SortKey};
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
    Namespace {
        entries: Vec<FileEntry>,
        targets: HashMap<String, String>,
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
    pub dir_arc: Arc<str>,
    /// Precomputed tag sort ranks for entries in the current directory (`lowercase name -> rank`).
    pub tag_ranks: HashMap<String, u8>,
    /// Visible entries: `all` (when filtered) or the full sorted listing.
    pub entries: Vec<FileEntry>,
    /// Full sorted listing kept only while `filter` is non-empty (avoids cloning 100k entries).
    all: Option<Vec<FileEntry>>,
    /// Virtual display-name -> shell target path for namespace views (`Network`, `\\wsl$`).
    pub targets: HashMap<String, String>,
    /// Case-insensitive name filter from the search box (empty = no filter).
    filter: String,
    facet_filter: FilterSpec,
    stats_gen: u64,
    stats_cache: Option<(u64, CategoryStats)>,
    pub filter_error: Option<String>,
    pub search_scope: SearchScope,
    pub state: LoadState,
    pub last_error: Option<CoreError>,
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
            dir_arc: Arc::from(""),
            tag_ranks: HashMap::new(),
            entries: Vec::new(),
            all: None,
            targets: HashMap::new(),
            filter: String::new(),
            facet_filter: FilterSpec::default(),
            stats_gen: 0,
            stats_cache: None,
            filter_error: None,
            search_scope: SearchScope::CurrentFolder,
            state: LoadState::Ready,
            last_error: None,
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
        self.dir_arc = Arc::from(path.as_str());
        self.tag_ranks.clear();
        self.entries.clear();
        self.all = None;
        self.targets.clear();
        self.filter.clear();
        self.facet_filter.clear();
        self.stats_gen += 1;
        self.filter_error = None;
        self.searching = None;
        self.refreshing = false;
        self.state = LoadState::Loading;
        self.last_error = None;
        self.spawn_listing(path, notify);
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
            dir_arc: Arc::clone(&self.dir_arc),
            generation: self.generation,
            token,
            tx: self.tx.clone(),
            wake: Arc::clone(&self.wake_pending),
            sort: self.sort,
            descending: self.descending,
            show_hidden: crate::display::opts().hidden,
            is_refresh: self.refreshing,
            tag_ranks: self.tag_ranks.clone(),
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
        self.dir_arc = Arc::from(marker);
        self.tag_ranks.clear();
        self.searching = None;
        self.entries.clear();
        self.all = None;
        self.targets.clear();
        self.filter.clear();
        self.facet_filter.clear();
        self.stats_gen += 1;
        self.state = state;
        self.last_error = None;
    }

    /// Shows the virtual Home page: no listing, nothing selected.
    pub fn show_home(&mut self, home: &str) {
        self.show_virtual(home, LoadState::Ready);
    }

    /// Shows an already-populated virtual list (e.g. a color tag filter).
    pub fn show_virtual_entries(&mut self, marker: &str, entries: Vec<FileEntry>) {
        self.show_virtual(marker, LoadState::Ready);
        self.entries = entries;
        self.stats_gen += 1;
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
                Payload::Namespace {
                    entries,
                    targets,
                    sort,
                    descending,
                } => {
                    self.refreshing = false;
                    self.state = LoadState::Ready;
                    self.cancel = None;
                    self.targets = targets;
                    self.apply_sorted_listing(entries, sort, descending);
                }
                Payload::SearchBatch(batch, done) => self.apply_search_batch(batch, done),
                Payload::Error(e) => {
                    self.refreshing = false;
                    self.state = LoadState::Failed(e.to_string());
                    self.last_error = Some(e);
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
        self.stats_gen += 1;
        if sort != self.sort || descending != self.descending {
            precompute_sort_ranks(&mut entries, &self.tag_ranks);
            sort_entries(&mut entries, self.sort, self.descending);
        }
        if !self.has_any_filter() {
            self.all = None;
            self.entries = entries;
        } else {
            self.all = Some(entries);
            self.refilter_combined();
        }
    }

    fn apply_search_batch(&mut self, batch: Vec<FileEntry>, done: bool) {
        self.stats_gen += 1;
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
            precompute_sort_ranks(all, &self.tag_ranks);
            sort_entries(all, self.sort, self.descending);
            self.refilter_combined();
        } else {
            precompute_sort_ranks(&mut self.entries, &self.tag_ranks);
            sort_entries(&mut self.entries, self.sort, self.descending);
        }
    }

    /// Sets the search filter and recomputes the visible entries.
    pub fn set_filter(&mut self, query: &str) {
        self.filter = query.to_owned();
        self.sync_filter_storage();
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Entries listed before filtering.
    pub fn total(&self) -> usize {
        self.all.as_ref().map_or(self.entries.len(), Vec::len)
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

    /// First entry after `from` whose name starts with `prefix` (wrapping, Vietnamese-folded).
    pub fn find_prefix(&self, prefix: &str, from: usize) -> Option<usize> {
        let prefix = luna_core::fuzzy::fold_vi_ascii(prefix);
        let n = self.entries.len();
        (1..=n)
            .map(|k| (from + k) % n.max(1))
            .find(|&i| luna_core::fuzzy::fold_vi_ascii(&self.entries[i].name).starts_with(&prefix))
    }
}

#[allow(dead_code)]
fn matches(e: &FileEntry, needle: &str) -> bool {
    needle.is_empty() || e.name.to_lowercase().contains(needle)
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
