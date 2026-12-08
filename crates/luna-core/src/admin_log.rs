//! Persistent rotating log of elevated `luna-admin.exe` operations (`admin_ops.log`, max ~1 MB).

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::settings::data_dir;

pub const MAX_LOG_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminLogEntry {
    pub timestamp: String,
    pub op: String,
    pub path: String,
    pub result: String,
}

pub fn default_log_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join("admin_ops.log"))
}

/// Appends one tab-separated log line and rotates when the log exceeds ~1 MB.
pub fn append_entry(path: &Path, op: &str, target: &str, result: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let clean = |s: &str| s.replace(['\t', '\r', '\n'], " ");
    let line = format!(
        "{}\t{}\t{}\t{}\n",
        utc_timestamp_now(),
        clean(op),
        clean(target),
        clean(result)
    );
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
    rotate_if_oversized(path, MAX_LOG_BYTES);
}

pub fn rotate_if_oversized(path: &Path, max_bytes: usize) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.len() as usize <= max_bytes {
        return;
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let target = max_bytes / 2;
    let slice_start = text.len().saturating_sub(target);
    let cut = text[slice_start..]
        .find('\n')
        .map_or(slice_start, |off| slice_start + off + 1);
    let tmp = path.with_extension("log.tmp");
    if std::fs::write(&tmp, &text[cut..]).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

pub fn read_recent(path: &Path, max_entries: usize) -> Vec<AdminLogEntry> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut all: Vec<AdminLogEntry> = text
        .lines()
        .filter_map(|line| {
            let mut p = line.splitn(4, '\t');
            Some(AdminLogEntry {
                timestamp: p.next()?.to_owned(),
                op: p.next()?.to_owned(),
                path: p.next()?.to_owned(),
                result: p.next()?.to_owned(),
            })
        })
        .collect();
    if all.len() > max_entries {
        all.drain(..all.len() - max_entries);
    }
    all.reverse();
    all
}

pub fn clear_log(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn utc_timestamp_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (y, m, d, hh, mm, ss) = format_unix_utc(secs);
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02}Z")
}

fn format_unix_utc(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86400) as i64;
    let rem = (secs % 86400) as u32;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    // Howard Hinnant civil-from-days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32, hh, mm, ss)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_rotates_and_clears() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("admin_ops.log");
        append_entry(&p, "copy", r"C:\Protected\a.txt", "ok");
        append_entry(&p, "delete", r"C:\Protected\b.txt", "cancelled");
        let entries = read_recent(&p, 10);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].op, "delete");
        assert_eq!(entries[1].op, "copy");

        // Trigger rotation under a small test ceiling.
        let big = "2026-01-01 00:00:00Z\top\tC:\\x\tok\n".repeat(40);
        std::fs::write(&p, &big).unwrap();
        rotate_if_oversized(&p, 512);
        assert!(std::fs::metadata(&p).unwrap().len() <= 512);

        clear_log(&p).unwrap();
        assert!(read_recent(&p, 10).is_empty());
    }
}
