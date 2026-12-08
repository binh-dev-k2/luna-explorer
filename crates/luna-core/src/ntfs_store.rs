//! Compact Struct-of-Arrays (SoA) NTFS/tree search index, shared NameTable,
//! parallel unique-name search, and incremental USN/folder update helpers.

#[path = "ntfs_store_delta.rs"]
mod delta;
#[path = "ntfs_store_io.rs"]
mod io;

pub use io::default_path;

use std::collections::HashMap;
use std::path::Path;

use crate::fuzzy::fold_vi_ascii;
use crate::ntfs_soa::{NameInterner, NameTable, ATTR_DIR, ATTR_TOMBSTONE, ROOT_PARENT};
use crate::CoreError;

pub(crate) const MFT_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;
pub(crate) const ROOT_REF: u64 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    pub file_ref: u64,
    pub parent_ref: u64,
    pub is_dir: bool,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UsnDeltaKind {
    Upsert {
        parent_ref: u64,
        is_dir: bool,
        name: String,
    },
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsnDelta {
    pub file_ref: u64,
    pub usn: i64,
    pub kind: UsnDeltaKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeIndex {
    /// Volume drive prefix without trailing backslash, e.g. `"C:"` or `"D:"`.
    pub drive: String,
    pub journal_id: u64,
    pub next_usn: i64,
    pub parent_id: Vec<u32>,
    pub name_id: Vec<u32>,
    pub attrs: Vec<u8>,
    pub names: NameTable,
    pub dir_refs: Vec<(u64, u32)>,
    extra_refs: HashMap<u64, u32>,
    active_count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchIndex {
    pub volumes: Vec<VolumeIndex>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexHit {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

impl VolumeIndex {
    pub fn new(
        drive: impl Into<String>,
        journal_id: u64,
        next_usn: i64,
        entries: Vec<IndexEntry>,
    ) -> Self {
        let mut by_ref: HashMap<u64, u32> = HashMap::with_capacity(entries.len());
        for (i, e) in entries.iter().enumerate() {
            if !e.name.is_empty() {
                by_ref.insert(e.file_ref & MFT_MASK, i as u32);
            }
        }
        let mut interner = NameInterner::with_capacity(entries.len() / 2);
        let mut parent_id = Vec::with_capacity(entries.len());
        let mut name_id = Vec::with_capacity(entries.len());
        let mut attrs = Vec::with_capacity(entries.len());
        let mut dir_refs = Vec::new();
        let mut extra_refs = HashMap::new();
        let small = entries.len() <= 64_000;
        for (i, e) in entries.iter().enumerate() {
            let pid = match e.parent_ref & MFT_MASK {
                0 | ROOT_REF => ROOT_PARENT,
                pr => by_ref.get(&pr).copied().unwrap_or(ROOT_PARENT),
            };
            parent_id.push(pid);
            name_id.push(interner.intern(&e.name));
            let a = if e.is_dir { ATTR_DIR } else { 0 };
            attrs.push(a);
            if e.is_dir {
                dir_refs.push((e.file_ref & MFT_MASK, i as u32));
            }
            if small && !e.name.is_empty() {
                extra_refs.insert(e.file_ref & MFT_MASK, i as u32);
            }
        }
        dir_refs.sort_unstable_by_key(|&(fref, _)| fref);
        let mut names = interner.finish();
        names.shrink_to_fit();
        parent_id.shrink_to_fit();
        name_id.shrink_to_fit();
        attrs.shrink_to_fit();
        dir_refs.shrink_to_fit();
        Self {
            drive: drive.into(),
            journal_id,
            next_usn,
            parent_id,
            name_id,
            attrs,
            names,
            dir_refs,
            extra_refs,
            active_count: by_ref.len(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_parts(
        drive: String,
        journal_id: u64,
        next_usn: i64,
        parent_id: Vec<u32>,
        name_id: Vec<u32>,
        attrs: Vec<u8>,
        names: NameTable,
        mut dir_refs: Vec<(u64, u32)>,
    ) -> Self {
        dir_refs.sort_unstable_by_key(|&(fref, _)| fref);
        let active_count = attrs.iter().filter(|&&a| a & ATTR_TOMBSTONE == 0).count();
        Self {
            drive,
            journal_id,
            next_usn,
            parent_id,
            name_id,
            attrs,
            names,
            dir_refs,
            extra_refs: HashMap::new(),
            active_count,
        }
    }

    pub fn active_len(&self) -> usize {
        self.active_count
    }

    pub fn is_dir(&self, idx: usize) -> bool {
        (self.attrs[idx] & ATTR_DIR) != 0
    }

    pub fn is_alive(&self, idx: usize) -> bool {
        idx < self.attrs.len() && (self.attrs[idx] & ATTR_TOMBSTONE) == 0
    }

    pub fn name_of(&self, idx: usize) -> &str {
        self.names.get(self.name_id[idx])
    }

    pub fn find_dir_id(&self, file_ref: u64) -> Option<u32> {
        let key = file_ref & MFT_MASK;
        self.dir_refs
            .binary_search_by_key(&key, |&(r, _)| r)
            .ok()
            .map(|p| self.dir_refs[p].1)
    }

    pub fn memory_bytes(&self) -> usize {
        self.drive.capacity()
            + self.parent_id.capacity() * size_of::<u32>()
            + self.name_id.capacity() * size_of::<u32>()
            + self.attrs.capacity()
            + self.names.memory_bytes()
            + self.dir_refs.capacity() * size_of::<(u64, u32)>()
    }

    pub fn resolve_parent_dir(&self, parent_id: u32) -> Option<String> {
        if parent_id == ROOT_PARENT {
            return Some(format!("{}\\", self.drive));
        }
        self.resolve_path(parent_id as usize)
    }

    pub fn resolve_path(&self, idx: usize) -> Option<String> {
        if !self.is_alive(idx) {
            return None;
        }
        let leaf = self.name_of(idx);
        if leaf.is_empty() {
            return None;
        }
        let mut parts = vec![leaf];
        let mut parent = self.parent_id[idx];
        for _ in 0..64 {
            if parent == ROOT_PARENT {
                break;
            }
            let pi = parent as usize;
            if !self.is_alive(pi) {
                return None;
            }
            let pname = self.name_of(pi);
            if pname.is_empty() {
                break;
            }
            parts.push(pname);
            let next = self.parent_id[pi];
            if next == parent {
                break;
            }
            parent = next;
        }
        let mut path = String::with_capacity(self.drive.len() + 64);
        path.push_str(&self.drive);
        for seg in parts.into_iter().rev() {
            path.push('\\');
            path.push_str(seg);
        }
        Some(path)
    }

    pub fn mark_tombstone(&mut self, idx: usize) {
        if self.is_alive(idx) {
            self.attrs[idx] |= ATTR_TOMBSTONE;
            self.active_count = self.active_count.saturating_sub(1);
        }
    }

    pub(crate) fn set_active_len(&mut self, len: usize) {
        self.active_count = len;
    }

    pub(crate) fn extra_refs_snapshot(&self) -> Vec<(u64, u32)> {
        self.extra_refs.iter().map(|(&k, &v)| (k, v)).collect()
    }

    pub(crate) fn restore_extra_refs(&mut self, pairs: Vec<(u64, u32)>) {
        self.extra_refs.extend(pairs);
    }
}

pub fn is_system_metafile(name: &str, parent_ref: u64) -> bool {
    name.is_empty()
        || name == "."
        || name == ".."
        || (name.starts_with('$') && (parent_ref & MFT_MASK) == ROOT_REF)
}

impl SearchIndex {
    pub fn total_entries(&self) -> usize {
        self.volumes.iter().map(VolumeIndex::active_len).sum()
    }

    pub fn memory_bytes(&self) -> usize {
        self.volumes.iter().map(VolumeIndex::memory_bytes).sum()
    }

    /// Searches all indexed volumes for `query` (>= 2 folded chars) via parallel unique-name matching.
    pub fn search(&self, query: &str, limit: usize) -> Vec<IndexHit> {
        self.search_filtered(query, limit, |_| true)
    }

    pub fn search_accessible(
        &self,
        query: &str,
        limit: usize,
        cache: &mut crate::ntfs_access::DirAccessCache,
    ) -> Vec<IndexHit> {
        self.search_filtered(query, limit, |p| cache.can_list_parent(p))
    }

    pub fn search_filtered(
        &self,
        query: &str,
        limit: usize,
        mut allow: impl FnMut(&str) -> bool,
    ) -> Vec<IndexHit> {
        let q = fold_vi_ascii(query.trim());
        if q.chars().count() < 2 || limit == 0 {
            return Vec::new();
        }
        let mut ranked: Vec<(u8, usize, usize, usize)> = Vec::new();
        for (vi, vol) in self.volumes.iter().enumerate() {
            let name_tiers = vol.names.match_parallel(&|name| {
                if name.is_empty() || name == "." || name == ".." {
                    return 0;
                }
                let folded = fold_vi_ascii(name);
                if folded.starts_with(&q) {
                    3
                } else if folded
                    .split([' ', '-', '_', '.'])
                    .any(|w| w.starts_with(&q))
                {
                    2
                } else if folded.contains(&q) {
                    1
                } else {
                    0
                }
            });
            for (ei, (&nid, &attr)) in vol.name_id.iter().zip(vol.attrs.iter()).enumerate() {
                if (attr & ATTR_TOMBSTONE) != 0 {
                    continue;
                }
                let tier = name_tiers.get(nid as usize).copied().unwrap_or(0);
                if tier == 0 {
                    continue;
                }
                let name = vol.names.get(nid);
                if name.starts_with('$') && vol.parent_id[ei] == ROOT_PARENT {
                    continue;
                }
                ranked.push((tier, name.len(), vi, ei));
            }
        }
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let mut out = Vec::with_capacity(limit.min(ranked.len()));
        for (_, _, vi, ei) in ranked {
            if out.len() >= limit {
                break;
            }
            let vol = &self.volumes[vi];
            if let Some(path) = vol.resolve_path(ei).filter(|p| allow(p)) {
                out.push(IndexHit {
                    name: vol.name_of(ei).to_owned(),
                    path,
                    is_dir: vol.is_dir(ei),
                });
            }
        }
        out
    }

    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        io::save(self, path)
    }

    pub fn load(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        Self::decode(&bytes)
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        io::decode(bytes)
    }
}

#[cfg(test)]
#[path = "ntfs_store_tests.rs"]
mod tests;
