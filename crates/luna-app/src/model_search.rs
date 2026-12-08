//! Subfolder & global-index search dispatch and cancellation on [`DirModel`].

use super::{worker, DirModel, LoadState, SEARCH_MAX};
use luna_core::ntfs_store::SearchIndex;
use luna_core::search_query::{SearchQuery, SearchScope};
use luna_core::CancelToken;

impl DirModel {
    /// Replaces the listing with a recursive or global-index search (streams batches).
    pub fn search<N>(
        &mut self,
        query: &str,
        scope: SearchScope,
        index: Option<&SearchIndex>,
        notify: N,
    ) where
        N: Fn() + Send + 'static,
    {
        let compiled = match SearchQuery::parse(query) {
            Ok(q) => q,
            Err(err) => {
                self.filter_error = Some(err);
                self.entries.clear();
                self.state = LoadState::Ready;
                return;
            }
        };
        self.filter_error = None;
        self.entries.clear();
        self.all = None;
        self.refreshing = false;
        self.filter.clear();
        self.facet_filter.clear();
        self.stats_gen += 1;
        self.search_scope = scope;
        self.searching = Some(query.to_owned());
        self.state = LoadState::Loading;
        if let Some(old) = self.cancel.take() {
            old.cancel();
        }
        self.generation += 1;
        let token = CancelToken::default();
        self.cancel = Some(token.clone());
        match (scope, index) {
            (SearchScope::Everywhere, Some(idx)) => {
                let idx_clone = idx.clone();
                worker::spawn_index_search(
                    idx_clone,
                    compiled,
                    crate::display::opts().hidden,
                    self.generation,
                    token,
                    self.tx.clone(),
                    notify,
                );
            }
            _ => {
                let root = self.path.clone();
                worker::spawn_search(
                    root,
                    query.to_owned(),
                    crate::display::opts().hidden,
                    self.generation,
                    token,
                    self.tx.clone(),
                    notify,
                );
            }
        }
    }

    pub fn cancel_search(&mut self) -> bool {
        if self.searching.is_some() && self.state == LoadState::Loading {
            if let Some(c) = self.cancel.take() {
                c.cancel();
            }
            self.state = LoadState::Ready;
            self.resort();
            return true;
        }
        false
    }

    pub fn hide_search_entry(&mut self, index: usize) {
        if index < self.entries.len() {
            let removed = self.entries.remove(index);
            if let Some(all) = self.all.as_mut() {
                if let Some(p) = all.iter().position(|e| e.name == removed.name) {
                    all.remove(p);
                }
            }
            self.stats_gen += 1;
        }
    }

    pub fn is_at_search_cap(&self) -> bool {
        self.entries.len() >= SEARCH_MAX
    }
}
