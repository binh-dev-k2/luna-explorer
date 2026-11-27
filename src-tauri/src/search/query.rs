use crate::error::AppError;
use crate::fs::drives::list_ntfs_drives_sync;
use crate::fs::list::normalize_extended_path;
use crate::model::{CancelToken, SearchHit, SearchResponse};
use crate::search::index::MftVolumeIndex;
use crate::search::usn::MftManager;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub use super::query_fallback::search_dir_fallback;
pub(crate) use super::query_parse::{ext_from_name, matches_filters};
pub use super::query_parse::{parse_search_query, CmpOp, DateFilter, ParsedQuery, SizeFilter};

/// Maximum number of ranked search results returned per query.
pub const MAX_SEARCH_HITS: usize = 500;

pub(crate) fn build_pattern(parsed: &ParsedQuery) -> Option<Pattern> {
    (!parsed.text.is_empty())
        .then(|| Pattern::parse(&parsed.text, CaseMatching::Smart, Normalization::Smart))
}

pub(crate) fn score_name(
    pattern: Option<&Pattern>,
    matcher: &mut Matcher,
    buf: &mut Vec<char>,
    name: &str,
) -> Option<u32> {
    match pattern {
        Some(pat) => {
            buf.clear();
            pat.score(Utf32Str::new(name, buf), matcher)
        }
        None => Some(1),
    }
}

/// Searches an in-memory `$MFT` volume index using `nucleo-matcher`, lazily building top-500 paths.
pub fn search_mft_index(
    index: &MftVolumeIndex,
    parsed: &ParsedQuery,
    scope_extended: Option<&str>,
    now_ms: i64,
    cancel: &CancelToken,
) -> Vec<SearchHit> {
    if parsed.is_empty() || cancel.is_cancelled() {
        return Vec::new();
    }
    let scope_idx = match scope_extended {
        Some(s) => match index.resolve_dir_idx(s) {
            Some(idx) => Some(idx),
            None => return Vec::new(),
        },
        None => None,
    };
    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = build_pattern(parsed);
    let mut utf32_buf = Vec::with_capacity(128);
    let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::with_capacity(MAX_SEARCH_HITS + 1);
    let mut visited = 0u32;

    index.for_each_live_node(scope_idx, |idx, node, name| {
        visited = visited.wrapping_add(1);
        if (visited & 0x0FFF) == 0 && cancel.is_cancelled() {
            return false;
        }
        let ext = ext_from_name(name, node.is_dir);
        let modified_ms = i64::from(node.modified_sec) * 1000;
        if !matches_filters(
            &ext,
            node.own_size,
            modified_ms,
            node.is_dir,
            parsed,
            now_ms,
        ) {
            return true;
        }
        let Some(score) = score_name(pattern.as_ref(), &mut matcher, &mut utf32_buf, name) else {
            return true;
        };
        if heap.len() < MAX_SEARCH_HITS {
            heap.push(Reverse((score, idx)));
        } else if let Some(&Reverse((min_score, _))) = heap.peek() {
            if score > min_score {
                heap.pop();
                heap.push(Reverse((score, idx)));
            }
        }
        true
    });

    if cancel.is_cancelled() {
        return Vec::new();
    }
    let mut hits: Vec<SearchHit> = heap
        .into_iter()
        .filter_map(|Reverse((score, idx))| {
            let (path, parent_dir) = index.build_path(idx)?;
            let node = index.nodes.get(idx as usize)?;
            let name = index.node_name(node).to_owned();
            let ext = ext_from_name(&name, node.is_dir);
            Some(SearchHit {
                name,
                path,
                parent_dir,
                is_dir: node.is_dir,
                size: node.own_size,
                modified: i64::from(node.modified_sec) * 1000,
                ext,
                score,
            })
        })
        .collect();
    sort_hits(&mut hits);
    hits
}

pub(crate) fn sort_hits(hits: &mut [SearchHit]) {
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.path.len().cmp(&b.path.len()))
            .then_with(|| b.modified.cmp(&a.modified))
    });
}

/// Merges hit lists from multiple NTFS volumes and keeps the top `MAX_SEARCH_HITS`.
pub fn merge_ranked_hits(groups: Vec<Vec<SearchHit>>) -> Vec<SearchHit> {
    let total_len: usize = groups.iter().map(Vec::len).sum();
    let mut merged = Vec::with_capacity(total_len);
    for group in groups {
        merged.extend(group);
    }
    sort_hits(&mut merged);
    merged.truncate(MAX_SEARCH_HITS);
    merged
}

fn drive_letter_of(extended: &str) -> Option<char> {
    let body = extended.strip_prefix(r"\\?\")?;
    let bytes = body.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\'
        && !body.starts_with("UNC\\"))
    .then(|| (bytes[0] as char).to_ascii_uppercase())
}

fn is_drive_root_extended(extended: &str) -> bool {
    extended.len() == 7 && extended.starts_with(r"\\?\") && extended.ends_with(":\\")
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Core search coordinator separating MFT volume lookup from Win32 current-dir fallback.
pub fn search_with_mft_probe<F>(
    parsed: &ParsedQuery,
    scope: Option<&str>,
    fallback_dir: Option<&str>,
    ntfs_drives: &[char],
    now_ms: i64,
    cancel: &CancelToken,
    mut probe_mft: F,
) -> Result<SearchResponse, AppError>
where
    F: FnMut(char, Option<&str>) -> Option<Vec<SearchHit>>,
{
    if parsed.is_empty() || cancel.is_cancelled() {
        return Ok(SearchResponse {
            hits: Vec::new(),
            admin_required: false,
            searched_scope: None,
        });
    }
    let trimmed_scope = scope.map(str::trim).filter(|s| !s.is_empty());
    let trimmed_fallback = fallback_dir.map(str::trim).filter(|s| !s.is_empty());

    // Unscoped search runs across every mounted NTFS volume via MFT.
    if trimmed_scope.is_none() {
        let mut groups = Vec::new();
        let mut any_ready = false;
        for &drive in ntfs_drives {
            if cancel.is_cancelled() {
                return Ok(SearchResponse {
                    hits: Vec::new(),
                    admin_required: false,
                    searched_scope: None,
                });
            }
            if let Some(volume_hits) = probe_mft(drive, None) {
                any_ready = true;
                groups.push(volume_hits);
            }
        }
        if any_ready {
            return Ok(SearchResponse {
                hits: merge_ranked_hits(groups),
                admin_required: false,
                searched_scope: None,
            });
        }
        // Without admin/MFT access, restrict fallback strictly to the current folder.
        let hits = match trimmed_fallback {
            Some(dir) => search_dir_fallback(dir, parsed, now_ms, cancel)?,
            None => Vec::new(),
        };
        return Ok(SearchResponse {
            hits,
            admin_required: true,
            searched_scope: trimmed_fallback.map(str::to_owned),
        });
    }

    let raw_scope = trimmed_scope.unwrap_or_default();
    let ext_scope = normalize_extended_path(raw_scope)?;
    let drive_root = is_drive_root_extended(&ext_scope);
    if let Some(drive) = drive_letter_of(&ext_scope) {
        let mft_scope = (!drive_root).then_some(ext_scope.as_str());
        if let Some(hits) = probe_mft(drive, mft_scope) {
            return Ok(SearchResponse {
                hits,
                admin_required: false,
                searched_scope: Some(raw_scope.to_owned()),
            });
        }
    }
    if cancel.is_cancelled() {
        return Ok(SearchResponse {
            hits: Vec::new(),
            admin_required: false,
            searched_scope: None,
        });
    }
    if drive_root {
        let hits = match trimmed_fallback {
            Some(dir) => search_dir_fallback(dir, parsed, now_ms, cancel)?,
            None => Vec::new(),
        };
        return Ok(SearchResponse {
            hits,
            admin_required: true,
            searched_scope: trimmed_fallback.map(str::to_owned),
        });
    }
    let hits = search_dir_fallback(raw_scope, parsed, now_ms, cancel)?;
    Ok(SearchResponse {
        hits,
        admin_required: false,
        searched_scope: Some(raw_scope.to_owned()),
    })
}

/// Executes an instant search via NTFS `$MFT` across scoped or all NTFS drives, with safe current-dir fallback.
pub async fn search_entries(
    query: String,
    scope: Option<String>,
    fallback_dir: Option<String>,
    mft: Arc<MftManager>,
    cancel: CancelToken,
) -> Result<SearchResponse, AppError> {
    let parsed = parse_search_query(&query);
    if parsed.is_empty() || cancel.is_cancelled() {
        return Ok(SearchResponse {
            hits: Vec::new(),
            admin_required: false,
            searched_scope: None,
        });
    }
    tokio::task::spawn_blocking(move || {
        let now_ms = now_unix_ms();
        let ntfs_drives = if scope.as_deref().is_none_or(|s| s.trim().is_empty()) {
            list_ntfs_drives_sync()
        } else {
            Vec::new()
        };
        search_with_mft_probe(
            &parsed,
            scope.as_deref(),
            fallback_dir.as_deref(),
            &ntfs_drives,
            now_ms,
            &cancel,
            |drive, mft_scope| {
                mft.search_volume(drive, &cancel, |idx| {
                    search_mft_index(idx, &parsed, mft_scope, now_ms, &cancel)
                })
            },
        )
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))?
}
