use std::collections::HashMap;

/// Default maximum number of directory entries held in the in-memory TreeSize cache.
pub const DEFAULT_CACHE_MAX_ENTRIES: usize = 250_000;

/// Aggregated recursive metrics cached per directory path.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CachedDirMetrics {
    pub size: u64,
    pub allocated: u64,
    pub files: u64,
    pub folders: u64,
}

impl CachedDirMetrics {
    /// Accumulates child or file metrics using saturating arithmetic.
    pub fn add(&mut self, other: Self) {
        self.size = self.size.saturating_add(other.size);
        self.allocated = self.allocated.saturating_add(other.allocated);
        self.files = self.files.saturating_add(other.files);
        self.folders = self.folders.saturating_add(other.folders);
    }

    /// Accumulates a single file's logical and allocated bytes.
    pub fn add_file(&mut self, size: u64, allocated: u64) {
        self.size = self.size.saturating_add(size);
        self.allocated = self.allocated.saturating_add(allocated);
        self.files = self.files.saturating_add(1);
    }
}

fn is_drive_root(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() == 7 && b.starts_with(br"\\?\") {
        return b[4].is_ascii_alphabetic() && b[5] == b':' && b[6] == b'\\';
    }
    b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\'
}

fn is_unc_root(s: &str) -> bool {
    let Some(rest) = s.strip_prefix(r"\\?\unc\") else {
        return false;
    };
    !s.ends_with('\\') && rest.split('\\').filter(|p| !p.is_empty()).count() == 2
}

/// Joins an extended Windows directory path with a child name.
pub(crate) fn join_extended(parent: &str, name: &str) -> String {
    if parent.ends_with('\\') {
        format!("{parent}{name}")
    } else {
        format!("{parent}\\{name}")
    }
}

/// Normalizes a Windows path into a canonical lowercase cache key.
pub fn canonical_cache_key(extended_path: &str) -> String {
    let replaced = extended_path.trim().replace('/', "\\").to_lowercase();
    let (prefix, tail) = if let Some(rest) = replaced.strip_prefix(r"\\?\") {
        (r"\\?\", rest)
    } else if let Some(rest) = replaced.strip_prefix(r"\\") {
        (r"\\", rest)
    } else {
        ("", replaced.as_str())
    };
    let mut out = String::with_capacity(replaced.len());
    out.push_str(prefix);
    let mut prev_sep = false;
    for ch in tail.chars() {
        if ch == '\\' {
            if !prev_sep {
                out.push('\\');
                prev_sep = true;
            }
        } else {
            out.push(ch);
            prev_sep = false;
        }
    }
    while out.ends_with('\\') && !is_drive_root(&out) {
        out.pop();
    }
    out
}

fn parent_key(cur: &str) -> Option<String> {
    if is_drive_root(cur) || is_unc_root(cur) {
        return None;
    }
    let pos = cur.rfind('\\')?;
    let prefix = &cur[..pos];
    if prefix.is_empty() || prefix == r"\" || prefix == r"\\?" || prefix == r"\\?\unc" {
        return None;
    }
    if prefix.ends_with(':') {
        return Some(format!("{prefix}\\"));
    }
    if prefix
        .strip_prefix(r"\\?\unc\")
        .is_some_and(|r| !r.contains('\\'))
    {
        return None;
    }
    Some(prefix.to_owned())
}

fn collect_ancestors(key: &str) -> Vec<String> {
    let mut ancestors = Vec::new();
    let mut cur = key.to_owned();
    while let Some(parent) = parent_key(&cur) {
        ancestors.push(parent.clone());
        cur = parent;
    }
    ancestors
}

/// Bounded in-memory cache of directory size metrics keyed by canonical Windows paths.
pub struct DirSizeCache {
    entries: HashMap<String, CachedDirMetrics>,
    max_entries: usize,
    last_served_key: Option<String>,
}

impl Default for DirSizeCache {
    fn default() -> Self {
        Self::new(DEFAULT_CACHE_MAX_ENTRIES)
    }
}

impl DirSizeCache {
    /// Creates an empty cache bounded to `max_entries`.
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries,
            last_served_key: None,
        }
    }

    /// Returns cached metrics for `key` if present.
    pub fn get(&self, key: &str) -> Option<CachedDirMetrics> {
        self.entries.get(&canonical_cache_key(key)).copied()
    }

    /// Inserts directory metrics, clearing existing entries before exceeding `max_entries`.
    pub fn insert_many(&mut self, items: impl IntoIterator<Item = (String, CachedDirMetrics)>) {
        if self.max_entries == 0 {
            return;
        }
        for (raw_key, metrics) in items {
            let key = canonical_cache_key(&raw_key);
            if !self.entries.contains_key(&key) && self.entries.len() >= self.max_entries {
                self.entries.clear();
            }
            self.entries.insert(key, metrics);
        }
    }

    /// Removes `extended_path`, boundary-safe descendants, and ancestor prefixes.
    pub fn invalidate_path(&mut self, extended_path: &str) {
        let key = canonical_cache_key(extended_path);
        if key.is_empty() {
            return;
        }
        let desc_prefix = if key.ends_with('\\') {
            key.clone()
        } else {
            format!("{key}\\")
        };
        let ancestors = collect_ancestors(&key);
        let matches =
            |k: &str| k == key || k.starts_with(&desc_prefix) || ancestors.iter().any(|a| a == k);
        self.entries.retain(|k, _| !matches(k));
        if self.last_served_key.as_deref().is_some_and(matches) {
            self.last_served_key = None;
        }
    }

    /// Detects repeat requests for the same directory and invalidates its subtree on repeat.
    pub fn check_manual_rescan(&mut self, key: &str) -> bool {
        let norm = canonical_cache_key(key);
        let is_repeat = self.last_served_key.as_deref() == Some(norm.as_str());
        if is_repeat {
            self.invalidate_path(&norm);
        }
        self.last_served_key = Some(norm);
        is_repeat
    }

    /// Returns the number of cached directory entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when the cache holds no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
