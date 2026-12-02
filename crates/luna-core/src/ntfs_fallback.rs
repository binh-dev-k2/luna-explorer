//! Non-admin fallback scanner: indexes user profile folders at low background priority
//! only when raw NTFS MFT access (`CreateFileW \\.\X:`) returns `ERROR_ACCESS_DENIED`.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::ntfs_store::{IndexEntry, VolumeIndex};

pub(super) fn scan_user_roots(cancel: &AtomicBool) -> Vec<VolumeIndex> {
    let mut roots = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let p = std::path::PathBuf::from(profile);
        for sub in [
            "Desktop",
            "Documents",
            "Downloads",
            "Pictures",
            "Music",
            "Videos",
        ] {
            let candidate = p.join(sub);
            if candidate.is_dir() {
                roots.push(candidate);
            }
        }
    }
    let mut entries: Vec<IndexEntry> = Vec::new();
    let mut next_ref: u64 = 100;
    let drive = roots
        .first()
        .and_then(|r| r.to_str())
        .and_then(|s| s.get(..2))
        .unwrap_or("C:")
        .to_owned();
    let mut stack: Vec<(std::path::PathBuf, u64, usize)> = Vec::new();
    for r in roots {
        let components: Vec<String> = r
            .components()
            .filter_map(|c| match c {
                std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        let mut parent = 5u64;
        for (i, seg) in components.iter().enumerate() {
            let fref = next_ref;
            next_ref += 1;
            entries.push(IndexEntry {
                file_ref: fref,
                parent_ref: parent,
                is_dir: true,
                name: seg.clone(),
            });
            parent = fref;
            if i + 1 == components.len() {
                stack.push((r.clone(), fref, 0));
            }
        }
    }
    while let Some((dir, pref, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) || entries.len() >= 25_000 || depth > 5 {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in rd.flatten() {
            if cancel.load(Ordering::Relaxed) || entries.len() >= 25_000 {
                break;
            }
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.eq_ignore_ascii_case("node_modules") {
                continue;
            }
            let is_dir = item.file_type().is_ok_and(|t| t.is_dir());
            let fref = next_ref;
            next_ref += 1;
            entries.push(IndexEntry {
                file_ref: fref,
                parent_ref: pref,
                is_dir,
                name,
            });
            if is_dir {
                stack.push((item.path(), fref, depth + 1));
            }
        }
    }
    if entries.is_empty() {
        Vec::new()
    } else {
        vec![VolumeIndex::new(drive, 0, 0, entries)]
    }
}
