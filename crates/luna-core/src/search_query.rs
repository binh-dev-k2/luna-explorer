//! Search query parsing (plain, `*`/`?` wildcards, `re:` regex), result grouping,
//! global NTFS index querying, and CSV/TXT export formatting.

use std::borrow::Cow;
use std::os::windows::fs::MetadataExt;
use std::time::UNIX_EPOCH;

use regex::{Regex, RegexBuilder};

use crate::fuzzy::fold_vi_ascii;
use crate::group::GroupSection;
use crate::list::{CancelToken, FileEntry};
use crate::ntfs_soa::ROOT_PARENT;
use crate::ntfs_store::SearchIndex;

const REGEX_SIZE_LIMIT: usize = 256 * 1024;
const FLUSH_EVERY: usize = 64;
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;

fn format_regex_error(err: &regex::Error) -> String {
    let raw = err.to_string();
    let summary = raw
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix("error: "))
        .or_else(|| raw.lines().find(|l| !l.trim().is_empty()).map(str::trim))
        .unwrap_or("syntax error");
    format!("Invalid regex: {summary}")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchScope {
    #[default]
    CurrentFolder,
    Subfolders,
    Everywhere,
}

impl SearchScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::CurrentFolder => "This folder",
            Self::Subfolders => "This folder & subfolders",
            Self::Everywhere => "Everywhere",
        }
    }
}

#[derive(Clone, Debug)]
enum QueryKind {
    Plain(String),
    Wildcard { raw: Regex, folded: Regex },
    Regex(Regex),
}

fn build_wildcard_regex(src: &str) -> Result<Regex, String> {
    let mut pat = String::with_capacity(src.len() * 2 + 2);
    pat.push('^');
    for ch in src.chars() {
        match ch {
            '*' => pat.push_str(".*"),
            '?' => pat.push('.'),
            _ => pat.push_str(&regex::escape(&ch.to_string())),
        }
    }
    pat.push('$');
    RegexBuilder::new(&pat)
        .case_insensitive(true)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| format!("Invalid wildcard: {e}"))
}

#[derive(Clone, Debug)]
pub struct SearchQuery {
    pub raw: String,
    kind: QueryKind,
}

impl SearchQuery {
    /// Parses plain text, glob wildcards (`*`, `?`), or `re:<pattern>` regex safely with size caps.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(Self {
                raw: String::new(),
                kind: QueryKind::Plain(String::new()),
            });
        }
        if let Some(pat) = trimmed
            .strip_prefix("re:")
            .or_else(|| trimmed.strip_prefix("RE:"))
        {
            let pat = pat.trim();
            if pat.is_empty() {
                return Err("Empty regular expression".to_owned());
            }
            let re = RegexBuilder::new(pat)
                .case_insensitive(true)
                .size_limit(REGEX_SIZE_LIMIT)
                .dfa_size_limit(REGEX_SIZE_LIMIT)
                .build()
                .map_err(|e| format_regex_error(&e))?;
            return Ok(Self {
                raw: trimmed.to_owned(),
                kind: QueryKind::Regex(re),
            });
        }
        if trimmed.contains('*') || trimmed.contains('?') {
            let raw_re = build_wildcard_regex(trimmed)?;
            let folded_re = build_wildcard_regex(&fold_vi_ascii(trimmed))?;
            return Ok(Self {
                raw: trimmed.to_owned(),
                kind: QueryKind::Wildcard {
                    raw: raw_re,
                    folded: folded_re,
                },
            });
        }
        Ok(Self {
            raw: trimmed.to_owned(),
            kind: QueryKind::Plain(fold_vi_ascii(trimmed)),
        })
    }

    pub fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }

    pub fn matches_name(&self, name: &str) -> bool {
        let base = name.rsplit('\\').next().unwrap_or(name);
        match &self.kind {
            QueryKind::Plain(needle) => needle.is_empty() || fold_vi_ascii(base).contains(needle),
            QueryKind::Wildcard { raw, folded } => {
                raw.is_match(base) || folded.is_match(&fold_vi_ascii(base))
            }
            QueryKind::Regex(re) => re.is_match(base) || re.is_match(&fold_vi_ascii(base)),
        }
    }

    /// True when the base filename itself begins with or matches the query directly ("Name matches").
    pub fn is_name_match(&self, name: &str) -> bool {
        let base = name.rsplit('\\').next().unwrap_or(name);
        let folded = fold_vi_ascii(base);
        match &self.kind {
            QueryKind::Plain(needle) => {
                !needle.is_empty() && (folded == *needle || folded.starts_with(needle.as_str()))
            }
            QueryKind::Wildcard { raw, folded: fre } => {
                raw.find(base).is_some_and(|m| m.start() == 0)
                    || fre.find(&folded).is_some_and(|m| m.start() == 0)
            }
            QueryKind::Regex(re) => {
                re.find(&base.to_lowercase())
                    .is_some_and(|m| m.start() == 0)
                    || re.find(&folded).is_some_and(|m| m.start() == 0)
            }
        }
    }
}

/// Groups search hits into `"Name matches"` first, then `"Other matches"`.
pub fn partition_search_groups(entries: &[FileEntry], query: &SearchQuery) -> Vec<GroupSection> {
    if entries.is_empty() || query.is_empty() {
        return Vec::new();
    }
    let mut name_hits = Vec::new();
    let mut other_hits = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if query.is_name_match(&e.name) {
            name_hits.push(i);
        } else {
            other_hits.push(i);
        }
    }
    let mut out = Vec::new();
    if !name_hits.is_empty() {
        out.push(GroupSection {
            key: "search:name".to_owned(),
            label: "Name matches".to_owned(),
            indices: name_hits,
        });
    }
    if !other_hits.is_empty() {
        out.push(GroupSection {
            key: "search:other".to_owned(),
            label: "Other matches".to_owned(),
            indices: other_hits,
        });
    }
    out
}

fn unix_to_filetime(secs: u64) -> u64 {
    if secs == 0 {
        0
    } else {
        (secs.saturating_add(11_644_473_600)).saturating_mul(10_000_000)
    }
}

/// Queries the persistent SoA [`SearchIndex`] using parallel unique-name matching, hydrating size/mtime.
pub fn search_index_entries<F>(
    index: &SearchIndex,
    query: &SearchQuery,
    include_hidden: bool,
    max: usize,
    cancel: &CancelToken,
    mut on_batch: F,
) where
    F: FnMut(Vec<FileEntry>, bool),
{
    let mut batch = Vec::new();
    let mut total = 0usize;
    for vol in &index.volumes {
        let name_hits = vol.names.match_parallel(&|name| {
            if !name.is_empty() && name != "." && name != ".." && query.matches_name(name) {
                1
            } else {
                0
            }
        });
        for (i, (&nid, _)) in vol.name_id.iter().zip(vol.attrs.iter()).enumerate() {
            if cancel.is_cancelled() {
                return;
            }
            if !vol.is_alive(i) || name_hits.get(nid as usize).copied().unwrap_or(0) == 0 {
                continue;
            }
            if vol.parent_id[i] == ROOT_PARENT && vol.names.get(nid).starts_with('$') {
                continue;
            }
            let Some(full) = vol.resolve_path(i) else {
                continue;
            };
            let (size, modified, attrs) = match std::fs::symlink_metadata(&full) {
                Ok(m) => {
                    let mod_s = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs());
                    let a = m.file_attributes();
                    (
                        if m.is_dir() { 0 } else { m.len() },
                        unix_to_filetime(mod_s),
                        a,
                    )
                }
                Err(_) => continue,
            };
            if !include_hidden && (attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)) != 0 {
                continue;
            }
            batch.push(FileEntry::new(
                full,
                vol.is_dir(i),
                size,
                modified,
                0,
                attrs,
            ));
            total += 1;
            if total >= max {
                on_batch(std::mem::take(&mut batch), true);
                return;
            }
            if batch.len() >= FLUSH_EVERY {
                on_batch(std::mem::take(&mut batch), false);
            }
        }
    }
    on_batch(batch, true);
}

fn csv_cell(raw: &str) -> String {
    let safe: Cow<'_, str> = if raw.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        Cow::Owned(format!("'{raw}"))
    } else {
        Cow::Borrowed(raw)
    };
    if safe.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe.into_owned()
    }
}

/// Formats `(full_path, size, modified_filetime)` search results as `.csv` or tab-separated `.txt`.
pub fn export_results(rows: &[(String, u64, u64)], csv: bool) -> String {
    let mut out = String::new();
    if csv {
        out.push_str("Path,Size,Modified\r\n");
    } else {
        out.push_str("Path\tSize\tModified\r\n");
    }
    for (p, sz, mtime) in rows {
        let dt = crate::format::filetime(*mtime);
        if csv {
            out.push_str(&format!("{},{},{}\r\n", csv_cell(p), sz, csv_cell(&dt)));
        } else {
            out.push_str(&format!("{p}\t{sz}\t{dt}\r\n"));
        }
    }
    out
}

#[cfg(test)]
#[path = "search_query_tests.rs"]
mod tests;
