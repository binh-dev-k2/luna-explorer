//! Three-tier Duplicate Finder (`Size` -> `4KB head+tail pre-hash` -> `SHA-256`), cancellable.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::task_ops::TaskControl;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanCriteria {
    pub match_content: bool,
    pub match_name: bool,
    pub match_size: bool,
    pub min_kb: u64,
}

impl Default for ScanCriteria {
    fn default() -> Self {
        Self {
            match_content: true,
            match_name: false,
            match_size: true,
            min_kb: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupFile {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub modified: u64,
    pub checked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupGroup {
    pub label: String,
    pub size: u64,
    pub files: Vec<DupFile>,
}

const PREHASH_BYTES: usize = 4096;

fn prehash_file(path: &Path, size: u64) -> Option<[u8; 32]> {
    let mut f = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; PREHASH_BYTES];
    let n = f.read(&mut buf).ok()?;
    hasher.update(&buf[..n]);
    if size > PREHASH_BYTES as u64 {
        let tail_start = size.saturating_sub(PREHASH_BYTES as u64);
        let _ = f.seek(SeekFrom::Start(tail_start));
        let n2 = f.read(&mut buf).ok()?;
        hasher.update(&buf[..n2]);
    }
    Some(hasher.finalize().into())
}

fn fullhash_file(path: &Path, ctrl: &TaskControl) -> Option<[u8; 32]> {
    let mut f = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        if !ctrl.checkpoint() {
            return None;
        }
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hasher.finalize().into())
}

fn mtime_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

fn walk_candidates(
    roots: &[String],
    min_bytes: u64,
    ctrl: &TaskControl,
) -> Vec<(PathBuf, u64, u64)> {
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
    while let Some(p) = stack.pop() {
        if !ctrl.checkpoint() {
            break;
        }
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&p) {
                for e in rd.flatten() {
                    stack.push(e.path());
                }
            }
        } else if meta.len() >= min_bytes {
            out.push((p, meta.len(), mtime_secs(&meta)));
        }
    }
    out
}

#[derive(Hash, PartialEq, Eq)]
struct CoarseKey {
    size: Option<u64>,
    name: Option<String>,
}

/// Scans `roots` for duplicate files, calling `on_progress(done, total)` periodically.
pub fn scan_duplicates(
    roots: &[String],
    crit: &ScanCriteria,
    ctrl: &TaskControl,
    mut on_progress: impl FnMut(usize, usize),
) -> (Vec<DupGroup>, bool) {
    let min_bytes = crit.min_kb.saturating_mul(1024);
    let files = walk_candidates(roots, min_bytes, ctrl);
    if ctrl.is_cancelled() {
        return (Vec::new(), true);
    }

    let mut coarse: HashMap<CoarseKey, Vec<(PathBuf, u64, u64)>> = HashMap::new();
    for (p, sz, mt) in files {
        let key = CoarseKey {
            size: (crit.match_size || crit.match_content).then_some(sz),
            name: crit.match_name.then(|| {
                p.file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default()
            }),
        };
        coarse.entry(key).or_default().push((p, sz, mt));
    }

    let candidate_buckets: Vec<_> = coarse.into_iter().filter(|(_, v)| v.len() >= 2).collect();
    let total_cand: usize = candidate_buckets.iter().map(|(_, v)| v.len()).sum();
    let mut checked_cand = 0usize;
    let mut groups = Vec::new();

    if !crit.match_content {
        for (key, bucket) in candidate_buckets {
            let sz = bucket[0].1;
            let label = key.name.unwrap_or_else(|| format!("{} bytes", sz));
            groups.push(make_group(label, sz, bucket));
        }
    } else {
        type HashBuckets = HashMap<(u64, Option<String>, [u8; 32]), Vec<(PathBuf, u64, u64)>>;
        let mut pre_map = HashBuckets::new();
        for (key, bucket) in candidate_buckets {
            for (p, sz, mt) in bucket {
                if !ctrl.checkpoint() {
                    return (groups, true);
                }
                checked_cand += 1;
                if checked_cand.is_multiple_of(16) {
                    on_progress(checked_cand, total_cand);
                }
                if let Some(ph) = prehash_file(&p, sz) {
                    pre_map
                        .entry((sz, key.name.clone(), ph))
                        .or_default()
                        .push((p, sz, mt));
                }
            }
        }
        let mut full_map = HashBuckets::new();
        for ((_sz, name, _), bucket) in pre_map.into_iter().filter(|(_, v)| v.len() >= 2) {
            for (p, sz, mt) in bucket {
                if !ctrl.checkpoint() {
                    return (groups, true);
                }
                if let Some(fh) = fullhash_file(&p, ctrl) {
                    full_map
                        .entry((sz, name.clone(), fh))
                        .or_default()
                        .push((p, sz, mt));
                }
            }
        }
        for ((sz, name, fh), bucket) in full_map.into_iter().filter(|(_, v)| v.len() >= 2) {
            let hex = format!("{:02x}{:02x}{:02x}{:02x}", fh[0], fh[1], fh[2], fh[3]);
            let label = match name {
                Some(n) => format!("{n} ({hex})"),
                None => format!("{hex} ({} bytes)", sz),
            };
            groups.push(make_group(label, sz, bucket));
        }
    }

    groups.sort_by(|a, b| {
        let wa = a
            .size
            .saturating_mul((a.files.len().saturating_sub(1)) as u64);
        let wb = b
            .size
            .saturating_mul((b.files.len().saturating_sub(1)) as u64);
        wb.cmp(&wa)
    });
    on_progress(total_cand, total_cand);
    (groups, false)
}

fn make_group(label: String, size: u64, mut bucket: Vec<(PathBuf, u64, u64)>) -> DupGroup {
    bucket.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    let files = bucket
        .into_iter()
        .enumerate()
        .map(|(i, (p, sz, mt))| DupFile {
            name: p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: p.to_string_lossy().into_owned(),
            size: sz,
            modified: mt,
            checked: i > 0, // Keep oldest/first file unchecked; select copies by default.
        })
        .collect();
    DupGroup { label, size, files }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn finds_content_duplicates_and_skips_different_content() {
        let dir = tempdir().unwrap();
        let payload_a = vec![b'A'; 4096];
        let payload_b = vec![b'B'; 4096];
        std::fs::write(dir.path().join("copy1.bin"), &payload_a).unwrap();
        std::fs::write(dir.path().join("copy2.bin"), &payload_a).unwrap();
        std::fs::write(dir.path().join("other.bin"), &payload_b).unwrap();
        std::fs::write(dir.path().join("tiny.bin"), b"hi").unwrap();

        let ctrl = TaskControl::new();
        let (groups, cancelled) = scan_duplicates(
            &[dir.path().to_string_lossy().into_owned()],
            &ScanCriteria::default(),
            &ctrl,
            |_, _| {},
        );
        assert!(!cancelled);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files.len(), 2);
        assert!(!groups[0].files[0].checked);
        assert!(groups[0].files[1].checked);
    }

    #[test]
    fn respects_name_and_size_mode_without_content_match() {
        let dir = tempdir().unwrap();
        let s1 = dir.path().join("sub1");
        let s2 = dir.path().join("sub2");
        std::fs::create_dir_all(&s1).unwrap();
        std::fs::create_dir_all(&s2).unwrap();
        std::fs::write(s1.join("item.dat"), vec![1u8; 2048]).unwrap();
        std::fs::write(s2.join("item.dat"), vec![2u8; 2048]).unwrap();
        let ctrl = TaskControl::new();
        let (groups, _) = scan_duplicates(
            &[dir.path().to_string_lossy().into_owned()],
            &ScanCriteria {
                match_content: false,
                match_name: true,
                match_size: true,
                min_kb: 1,
            },
            &ctrl,
            |_, _| {},
        );
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files.len(), 2);
    }
}
