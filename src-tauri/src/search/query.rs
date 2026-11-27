use crate::error::AppError;
use crate::fs::list::normalize_extended_path;
use crate::model::{CancelToken, SearchHit};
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
    let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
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

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Executes an instant search via NTFS `$MFT` when ready, falling back to Win32 recursive scan.
pub async fn search_entries(
    query: String,
    scope: Option<String>,
    mft: Arc<MftManager>,
    cancel: CancelToken,
) -> Result<Vec<SearchHit>, AppError> {
    let parsed = parse_search_query(&query);
    if parsed.is_empty() || cancel.is_cancelled() {
        return Ok(Vec::new());
    }
    tokio::task::spawn_blocking(move || {
        let now_ms = now_unix_ms();
        let trimmed_scope = scope.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let ext_scope = match trimmed_scope {
            Some(s) => Some(normalize_extended_path(s)?),
            None => None,
        };
        let drive = ext_scope
            .as_deref()
            .and_then(drive_letter_of)
            .unwrap_or('C');
        let is_drive_root = ext_scope
            .as_deref()
            .is_some_and(|s| s.len() == 7 && s.ends_with(":\\"));
        let mft_scope = if is_drive_root {
            None
        } else {
            ext_scope.as_deref()
        };
        if let Some(hits) = mft.search_volume(drive, &cancel, |idx| {
            search_mft_index(idx, &parsed, mft_scope, now_ms, &cancel)
        }) {
            return Ok(hits);
        }
        if cancel.is_cancelled() {
            return Ok(Vec::new());
        }
        let fallback_root = trimmed_scope.unwrap_or(r"C:\");
        search_dir_fallback(fallback_root, &parsed, now_ms, &cancel)
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))?
}
