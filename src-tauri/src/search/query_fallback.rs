use crate::error::AppError;
use crate::fs::list::{normalize_extended_path, stream_dir_sync, BATCH_SIZE};
use crate::model::{CancelToken, SearchHit};
use crate::search::query::{
    build_pattern, matches_filters, score_name, sort_hits, ParsedQuery, MAX_SEARCH_HITS,
};
use crate::shell::open::strip_extended_prefix;
use nucleo_matcher::pattern::Pattern;
use nucleo_matcher::{Config, Matcher};
use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

const MAX_FALLBACK_DEPTH: usize = 64;

#[derive(Eq, PartialEq)]
struct RankedHit {
    score: u32,
    path_len: usize,
    hit: SearchHit,
}

impl Ord for RankedHit {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.score
            .cmp(&other.score)
            .then_with(|| other.path_len.cmp(&self.path_len))
            .then_with(|| self.hit.modified.cmp(&other.hit.modified))
    }
}

impl PartialOrd for RankedHit {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn push_bounded(heap: &mut BinaryHeap<Reverse<RankedHit>>, hit: SearchHit) {
    let ranked = RankedHit {
        score: hit.score,
        path_len: hit.path.len(),
        hit,
    };
    if heap.len() < MAX_SEARCH_HITS {
        heap.push(Reverse(ranked));
    } else if let Some(min_top) = heap.peek() {
        if ranked > min_top.0 {
            heap.pop();
            heap.push(Reverse(ranked));
        }
    }
}

fn join_display(dir: &str, name: &str) -> String {
    if dir.ends_with('\\') {
        format!("{dir}{name}")
    } else {
        format!("{dir}\\{name}")
    }
}

fn scan_subtree(
    root_ext: String,
    parsed: &ParsedQuery,
    pattern: Option<&Pattern>,
    now_ms: i64,
    cancel: &CancelToken,
) -> Vec<SearchHit> {
    let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
    let mut utf32_buf = Vec::with_capacity(128);
    let mut heap: BinaryHeap<Reverse<RankedHit>> = BinaryHeap::with_capacity(MAX_SEARCH_HITS + 1);
    let mut stack = vec![(root_ext, 0usize)];

    while let Some((cur_ext, depth)) = stack.pop() {
        if cancel.is_cancelled() || depth >= MAX_FALLBACK_DEPTH {
            continue;
        }
        let parent_display = strip_extended_prefix(&cur_ext);
        let _ = stream_dir_sync(&cur_ext, 0, BATCH_SIZE, cancel, |batch| {
            for entry in batch.entries {
                if cancel.is_cancelled() {
                    break;
                }
                let is_reparse = (entry.attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
                let full_display = join_display(&parent_display, &entry.name);
                if matches_filters(
                    &entry.ext,
                    entry.size,
                    entry.modified,
                    entry.is_dir,
                    parsed,
                    now_ms,
                ) {
                    if let Some(score) =
                        score_name(pattern, &mut matcher, &mut utf32_buf, &entry.name)
                    {
                        push_bounded(
                            &mut heap,
                            SearchHit {
                                name: entry.name.clone(),
                                path: full_display,
                                parent_dir: parent_display.clone(),
                                is_dir: entry.is_dir,
                                size: entry.size,
                                modified: entry.modified,
                                ext: entry.ext,
                                score,
                            },
                        );
                    }
                }
                if entry.is_dir && !is_reparse {
                    let child_ext = join_display(&cur_ext, &entry.name);
                    stack.push((child_ext, depth + 1));
                }
            }
            Ok(())
        });
    }

    heap.into_iter().map(|Reverse(r)| r.hit).collect()
}

/// Parallel recursive search fallback using Win32 `FindFirstFileExW` + `rayon`, skipping junctions.
pub fn search_dir_fallback(
    scope: &str,
    parsed: &ParsedQuery,
    now_ms: i64,
    cancel: &CancelToken,
) -> Result<Vec<SearchHit>, AppError> {
    if parsed.is_empty() || cancel.is_cancelled() {
        return Ok(Vec::new());
    }
    let root_ext = normalize_extended_path(scope)?;
    let root_display = strip_extended_prefix(&root_ext);
    let pattern = build_pattern(parsed);
    let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
    let mut utf32_buf = Vec::with_capacity(128);
    let mut heap: BinaryHeap<Reverse<RankedHit>> = BinaryHeap::with_capacity(MAX_SEARCH_HITS + 1);
    let mut subdirs = Vec::new();

    stream_dir_sync(&root_ext, 0, BATCH_SIZE, cancel, |batch| {
        for entry in batch.entries {
            if cancel.is_cancelled() {
                break;
            }
            let is_reparse = (entry.attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
            if matches_filters(
                &entry.ext,
                entry.size,
                entry.modified,
                entry.is_dir,
                parsed,
                now_ms,
            ) {
                if let Some(score) =
                    score_name(pattern.as_ref(), &mut matcher, &mut utf32_buf, &entry.name)
                {
                    push_bounded(
                        &mut heap,
                        SearchHit {
                            name: entry.name.clone(),
                            path: join_display(&root_display, &entry.name),
                            parent_dir: root_display.clone(),
                            is_dir: entry.is_dir,
                            size: entry.size,
                            modified: entry.modified,
                            ext: entry.ext,
                            score,
                        },
                    );
                }
            }
            if entry.is_dir && !is_reparse {
                subdirs.push(join_display(&root_ext, &entry.name));
            }
        }
        Ok(())
    })?;

    if cancel.is_cancelled() {
        return Ok(Vec::new());
    }

    let sub_results: Vec<Vec<SearchHit>> = subdirs
        .into_par_iter()
        .map(|sub| scan_subtree(sub, parsed, pattern.as_ref(), now_ms, cancel))
        .collect();
    if cancel.is_cancelled() {
        return Ok(Vec::new());
    }

    for group in sub_results {
        for hit in group {
            push_bounded(&mut heap, hit);
        }
    }
    let mut hits: Vec<SearchHit> = heap.into_iter().map(|Reverse(r)| r.hit).collect();
    sort_hits(&mut hits);
    Ok(hits)
}
