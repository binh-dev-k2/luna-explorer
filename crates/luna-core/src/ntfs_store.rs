//! In-memory NTFS search index, incremental USN updates, fast lookup, and binary store.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::{settings, CoreError};

const MAGIC: &[u8; 8] = b"LUNAIDX1";
pub(crate) const MFT_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;
const ROOT_REF: u64 = 5;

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VolumeIndex {
    /// Volume drive prefix without trailing backslash, e.g. `"C:"` or `"D:"`.
    pub drive: String,
    pub journal_id: u64,
    pub next_usn: i64,
    pub entries: Vec<IndexEntry>,
    by_ref: HashMap<u64, usize>,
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
        let mut out = Self {
            drive: drive.into(),
            journal_id,
            next_usn,
            entries,
            by_ref: HashMap::new(),
        };
        out.rebuild_map();
        out
    }

    pub fn rebuild_map(&mut self) {
        self.by_ref.clear();
        self.by_ref.reserve(self.entries.len());
        for (i, e) in self.entries.iter().enumerate() {
            self.by_ref.insert(e.file_ref & MFT_MASK, i);
        }
    }

    pub fn resolve_path(&self, idx: usize) -> Option<String> {
        let entry = self.entries.get(idx)?;
        if entry.name.is_empty() {
            return None;
        }
        let mut parts = vec![entry.name.as_str()];
        let mut parent = entry.parent_ref & MFT_MASK;
        for _ in 0..64 {
            if parent == ROOT_REF || parent == 0 {
                break;
            }
            let Some(&pi) = self.by_ref.get(&parent) else {
                break;
            };
            let pe = &self.entries[pi];
            if pe.name.is_empty() {
                break;
            }
            parts.push(pe.name.as_str());
            let next = pe.parent_ref & MFT_MASK;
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

    pub fn apply_deltas(&mut self, deltas: &[UsnDelta]) {
        for d in deltas {
            let key = d.file_ref & MFT_MASK;
            match &d.kind {
                UsnDeltaKind::Delete => {
                    if let Some(&idx) = self.by_ref.get(&key) {
                        self.entries[idx].name.clear();
                        self.by_ref.remove(&key);
                    }
                }
                UsnDeltaKind::Upsert {
                    parent_ref,
                    is_dir,
                    name,
                } => {
                    if is_system_metafile(name, *parent_ref) {
                        continue;
                    }
                    if let Some(&idx) = self.by_ref.get(&key) {
                        self.entries[idx].parent_ref = *parent_ref;
                        self.entries[idx].is_dir = *is_dir;
                        self.entries[idx].name.clone_from(name);
                    } else {
                        let idx = self.entries.len();
                        self.entries.push(IndexEntry {
                            file_ref: key,
                            parent_ref: *parent_ref & MFT_MASK,
                            is_dir: *is_dir,
                            name: name.clone(),
                        });
                        self.by_ref.insert(key, idx);
                    }
                }
            }
            if d.usn > self.next_usn {
                self.next_usn = d.usn;
            }
        }
        if self.entries.len() > self.by_ref.len().saturating_mul(2).max(1024) {
            self.entries.retain(|e| !e.name.is_empty());
            self.rebuild_map();
        }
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
        self.volumes.iter().map(|v| v.by_ref.len()).sum()
    }

    /// Searches all indexed volumes for `query` (requires >= 2 characters), returning up to `limit`.
    pub fn search(&self, query: &str, limit: usize) -> Vec<IndexHit> {
        self.search_filtered(query, limit, |_| true)
    }

    /// Searches indexed volumes and filters out entries whose parent folder the current user
    /// lacks permission to list, checking via `cache`.
    pub fn search_accessible(
        &self,
        query: &str,
        limit: usize,
        cache: &mut crate::ntfs_access::DirAccessCache,
    ) -> Vec<IndexHit> {
        self.search_filtered(query, limit, |p| cache.can_list_parent(p))
    }

    fn search_filtered(
        &self,
        query: &str,
        limit: usize,
        mut allow: impl FnMut(&str) -> bool,
    ) -> Vec<IndexHit> {
        let q = query.trim().to_lowercase();
        if q.chars().count() < 2 || limit == 0 {
            return Vec::new();
        }
        let mut ranked: Vec<(u8, usize, usize, usize)> = Vec::new();
        for (vi, vol) in self.volumes.iter().enumerate() {
            for (ei, e) in vol.entries.iter().enumerate() {
                if e.name.is_empty() || is_system_metafile(&e.name, e.parent_ref) {
                    continue;
                }
                let lower = e.name.to_lowercase();
                let tier = if lower.starts_with(&q) {
                    3
                } else if lower.split([' ', '-', '_', '.']).any(|w| w.starts_with(&q)) {
                    2
                } else if lower.contains(&q) {
                    1
                } else {
                    continue;
                };
                ranked.push((tier, e.name.len(), vi, ei));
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
                    name: vol.entries[ei].name.clone(),
                    path,
                    is_dir: vol.entries[ei].is_dir,
                });
            }
        }
        out
    }

    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        let shown = path.to_string_lossy().into_owned();
        let io = |_| CoreError::InvalidPath(shown.clone());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let mut buf = Vec::with_capacity(64 * 1024);
        buf.extend_from_slice(MAGIC);
        buf.extend_from_slice(&(self.volumes.len() as u32).to_le_bytes());
        for vol in &self.volumes {
            write_str(&mut buf, &vol.drive);
            buf.extend_from_slice(&vol.journal_id.to_le_bytes());
            buf.extend_from_slice(&vol.next_usn.to_le_bytes());
            let active: Vec<&IndexEntry> =
                vol.entries.iter().filter(|e| !e.name.is_empty()).collect();
            buf.extend_from_slice(&(active.len() as u32).to_le_bytes());
            for e in active {
                buf.extend_from_slice(&(e.file_ref & MFT_MASK).to_le_bytes());
                buf.extend_from_slice(&(e.parent_ref & MFT_MASK).to_le_bytes());
                buf.push(u8::from(e.is_dir));
                write_str(&mut buf, &e.name);
            }
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, &buf).map_err(io)?;
        std::fs::rename(&tmp, path).map_err(io)
    }

    pub fn load(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        Self::decode(&bytes)
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 12 || &bytes[..8] != MAGIC {
            return None;
        }
        let mut off = 8;
        let vol_count = read_u32(bytes, &mut off)? as usize;
        if vol_count > 64 {
            return None;
        }
        let mut volumes = Vec::with_capacity(vol_count);
        for _ in 0..vol_count {
            let drive = read_str(bytes, &mut off)?;
            let journal_id = read_u64(bytes, &mut off)?;
            let next_usn = read_u64(bytes, &mut off)? as i64;
            let count = read_u32(bytes, &mut off)? as usize;
            let mut entries = Vec::with_capacity(count.min(1_000_000));
            for _ in 0..count {
                let file_ref = read_u64(bytes, &mut off)?;
                let parent_ref = read_u64(bytes, &mut off)?;
                let is_dir = *bytes.get(off)? != 0;
                off += 1;
                let name = read_str(bytes, &mut off)?;
                entries.push(IndexEntry {
                    file_ref,
                    parent_ref,
                    is_dir,
                    name,
                });
            }
            volumes.push(VolumeIndex::new(drive, journal_id, next_usn, entries));
        }
        Some(Self { volumes })
    }
}

pub fn default_path() -> Option<PathBuf> {
    settings::default_path().and_then(|p| p.parent().map(|d| d.join("search.idx")))
}

fn write_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    let len = bytes.len().min(u16::MAX as usize);
    buf.extend_from_slice(&(len as u16).to_le_bytes());
    buf.extend_from_slice(&bytes[..len]);
}

fn read_u32(bytes: &[u8], off: &mut usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let arr: [u8; 4] = bytes.get(*off..end)?.try_into().ok()?;
    *off = end;
    Some(u32::from_le_bytes(arr))
}

fn read_u64(bytes: &[u8], off: &mut usize) -> Option<u64> {
    let end = off.checked_add(8)?;
    let arr: [u8; 8] = bytes.get(*off..end)?.try_into().ok()?;
    *off = end;
    Some(u64::from_le_bytes(arr))
}

fn read_str(bytes: &[u8], off: &mut usize) -> Option<String> {
    let end = off.checked_add(2)?;
    let len = u16::from_le_bytes(bytes.get(*off..end)?.try_into().ok()?) as usize;
    *off = end;
    let str_end = off.checked_add(len)?;
    let slice = bytes.get(*off..str_end)?;
    *off = str_end;
    std::str::from_utf8(slice).ok().map(str::to_owned)
}

#[cfg(test)]
#[path = "ntfs_store_tests.rs"]
mod tests;
