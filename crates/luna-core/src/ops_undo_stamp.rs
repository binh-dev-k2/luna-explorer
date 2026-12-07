//! External modification verification stamps so Undo never clobbers externally modified files.

use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::ops_track::Change;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemStamp {
    pub path: String,
    pub is_dir: bool,
    pub len: u64,
    pub modified_ns: u128,
}

fn read_stamp(path: &str) -> Option<ItemStamp> {
    let meta = fs::symlink_metadata(path).ok()?;
    let is_dir = meta.is_dir();
    let modified_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    Some(ItemStamp {
        path: path.to_owned(),
        is_dir,
        len: if is_dir { 0 } else { meta.len() },
        modified_ns,
    })
}

fn base_name(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_owned()
}

/// Captures size/mtime stamps for all resulting target paths of `changes` (off UI thread).
pub fn capture_stamps(changes: &[Change]) -> Vec<ItemStamp> {
    let mut out = Vec::new();
    for c in changes {
        let p = match c {
            Change::Renamed { to, .. }
            | Change::Moved { to, .. }
            | Change::Copied { to }
            | Change::Created { path: to } => to.as_str(),
            Change::Recycled { bin, .. } => bin.as_str(),
        };
        if let Some(st) = read_stamp(p) {
            out.push(st);
        }
    }
    out
}

/// Verifies none of the target items in `changes` were externally modified/removed since recorded.
pub fn verify_stamps(changes: &[Change], stamps: &[ItemStamp]) -> Result<(), String> {
    for c in changes {
        match c {
            Change::Renamed { to, .. }
            | Change::Moved { to, .. }
            | Change::Copied { to }
            | Change::Created { path: to } => {
                let Some(prev) = stamps.iter().find(|s| s.path.eq_ignore_ascii_case(to)) else {
                    continue;
                };
                let Some(cur) = read_stamp(to) else {
                    return Err(base_name(to));
                };
                if prev.is_dir != cur.is_dir {
                    return Err(base_name(to));
                }
                if !prev.is_dir && (prev.len != cur.len || prev.modified_ns != cur.modified_ns) {
                    return Err(base_name(to));
                }
            }
            Change::Recycled { from, bin } => {
                if !stamps.is_empty() && (!Path::new(bin).exists() || Path::new(from).exists()) {
                    return Err(base_name(from));
                }
            }
        }
    }
    Ok(())
}
