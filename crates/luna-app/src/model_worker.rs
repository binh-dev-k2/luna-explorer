//! Background worker threads for folder streaming/sorting and recursive subtree search.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use super::{Event, Payload, SEARCH_MAX};
use luna_core::search::search_tree;
use luna_core::sort::{precompute_sort_ranks, sort_entries, SortKey};
use luna_core::zip_vfs::{list_dir, split_zip_path};
use luna_core::{stream_dir, CancelToken};

const FIRST_BATCH: usize = 512;

pub(super) struct ListJob<N> {
    pub path: String,
    pub dir_arc: Arc<str>,
    pub generation: u64,
    pub token: CancelToken,
    pub tx: Sender<Event>,
    pub wake: Arc<AtomicBool>,
    pub sort: SortKey,
    pub descending: bool,
    pub show_hidden: bool,
    pub is_refresh: bool,
    pub tag_ranks: HashMap<String, u8>,
    pub notify: N,
}

pub(super) fn spawn_list<N>(job: ListJob<N>)
where
    N: Fn() + Send + 'static,
{
    std::thread::spawn(move || {
        let ListJob {
            path,
            dir_arc,
            generation,
            token,
            tx,
            wake,
            sort,
            descending,
            show_hidden,
            is_refresh,
            tag_ranks,
            notify,
        } = job;
        let push = |payload: Payload| {
            let _ = tx.send(Event {
                generation,
                payload,
            });
            if !wake.swap(true, Ordering::AcqRel) {
                notify();
            }
        };
        if luna_core::shell_ns::is_shell_ns(&path) {
            match luna_core::shell_ns::list_namespace(&path, &token) {
                Ok((mut entries, targets)) => {
                    entries.retain(|e| show_hidden || !e.is_hidden());
                    precompute_sort_ranks(&mut entries, &tag_ranks);
                    sort_entries(&mut entries, sort, descending);
                    push(Payload::Namespace {
                        entries,
                        targets,
                        sort,
                        descending,
                    });
                }
                Err(e) if !token.is_cancelled() => push(Payload::Error(e)),
                Err(_) => {}
            }
            return;
        }
        if let Some((dev_id, segs)) = luna_core::wpd_path::parse_mtp_path(&path) {
            match luna_core::wpd::list_folder(&dev_id, &segs, &token) {
                Ok(mut entries) => {
                    entries.retain(|e| show_hidden || !e.is_hidden());
                    precompute_sort_ranks(&mut entries, &tag_ranks);
                    sort_entries(&mut entries, sort, descending);
                    push(Payload::Complete {
                        entries,
                        sort,
                        descending,
                    });
                }
                Err(e) if !token.is_cancelled() => push(Payload::Error(e)),
                Err(_) => {}
            }
            return;
        }
        if let Some((zip_path, inner)) = split_zip_path(&path) {
            match list_dir(&zip_path, &inner) {
                Ok(mut entries) => {
                    entries.retain(|e| show_hidden || !e.is_hidden());
                    precompute_sort_ranks(&mut entries, &tag_ranks);
                    sort_entries(&mut entries, sort, descending);
                    push(Payload::Complete {
                        entries,
                        sort,
                        descending,
                    });
                }
                Err(e) if !token.is_cancelled() => push(Payload::Error(e)),
                Err(_) => {}
            }
            return;
        }
        let mut full = Vec::new();
        let mut sent_first = false;
        let result = stream_dir(&path, FIRST_BATCH, &token, |batch, done| {
            full.extend(
                batch
                    .into_iter()
                    .filter(|e| show_hidden || !e.is_hidden())
                    .map(|mut e| {
                        if e.parent.is_none()
                            && !e.name.contains(":\\")
                            && !e.name.starts_with(r"\\")
                        {
                            e.parent = Some(Arc::clone(&dir_arc));
                        }
                        e
                    }),
            );
            if !done && !is_refresh && !sent_first && !full.is_empty() {
                sent_first = true;
                let mut first = full.clone();
                precompute_sort_ranks(&mut first, &tag_ranks);
                sort_entries(&mut first, sort, descending);
                push(Payload::First {
                    entries: first,
                    sort,
                    descending,
                });
            }
        });
        match result {
            Ok(()) if !token.is_cancelled() => {
                precompute_sort_ranks(&mut full, &tag_ranks);
                sort_entries(&mut full, sort, descending);
                push(Payload::Complete {
                    entries: full,
                    sort,
                    descending,
                });
            }
            Err(e) if !token.is_cancelled() => push(Payload::Error(e)),
            _ => {}
        }
    });
}

pub(super) fn spawn_search<N>(
    root: String,
    query: String,
    hidden: bool,
    generation: u64,
    token: CancelToken,
    tx: Sender<Event>,
    notify: N,
) where
    N: Fn() + Send + 'static,
{
    std::thread::spawn(move || {
        let send = |payload| {
            let _ = tx.send(Event {
                generation,
                payload,
            });
            notify();
        };
        let result = search_tree(&root, &query, hidden, SEARCH_MAX, &token, |batch, done| {
            send(Payload::SearchBatch(batch, done))
        });
        if let Err(e) = result {
            if !token.is_cancelled() {
                send(Payload::Error(e));
            }
        }
    });
}

pub(super) fn spawn_index_search<N>(
    index: luna_core::ntfs_store::SearchIndex,
    query: luna_core::search_query::SearchQuery,
    hidden: bool,
    generation: u64,
    token: CancelToken,
    tx: Sender<Event>,
    notify: N,
) where
    N: Fn() + Send + 'static,
{
    std::thread::spawn(move || {
        luna_core::search_query::search_index_entries(
            &index,
            &query,
            hidden,
            SEARCH_MAX,
            &token,
            |batch, done| {
                let _ = tx.send(Event {
                    generation,
                    payload: Payload::SearchBatch(batch, done),
                });
                notify();
            },
        );
    });
}
