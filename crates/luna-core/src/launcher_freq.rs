//! Persisted launch frequency map (`%LOCALAPPDATA%\Luna\launcher_freq.tsv`) for smart ranking.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::{settings, CoreError};

const MAX_ITEMS: usize = 500;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FreqMap {
    /// Keyed by lowercased path -> `(open_count, last_unix_secs, original_path)`.
    entries: HashMap<String, (u32, u64, String)>,
}

impl FreqMap {
    pub fn parse(text: &str) -> Self {
        let mut entries = HashMap::new();
        for line in text.lines() {
            let mut parts = line.splitn(3, '\t');
            let (Some(c), Some(ts), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            let (Ok(count), Ok(secs)) = (c.trim().parse::<u32>(), ts.trim().parse::<u64>()) else {
                continue;
            };
            let path = path.trim();
            if path.is_empty() || count == 0 {
                continue;
            }
            entries.insert(path.to_lowercase(), (count, secs, path.to_owned()));
        }
        Self { entries }
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    pub fn to_tsv(&self) -> String {
        let mut rows: Vec<&(u32, u64, String)> = self.entries.values().collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        rows.into_iter()
            .take(MAX_ITEMS)
            .map(|(c, ts, p)| format!("{c}\t{ts}\t{p}\n"))
            .collect()
    }

    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        let shown = path.to_string_lossy().into_owned();
        let io = |_| CoreError::InvalidPath(shown.clone());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.to_tsv()).map_err(io)?;
        std::fs::rename(&tmp, path).map_err(io)
    }

    pub fn record(&mut self, path: &str, now_secs: u64) {
        let clean = path.trim().replace(['\t', '\r', '\n'], "");
        if clean.is_empty() {
            return;
        }
        let key = clean.to_lowercase();
        let entry = self.entries.entry(key).or_insert((0, 0, clean));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = now_secs;
    }

    /// Frequency bonus added to Launcher score (`0..=800`).
    pub fn bonus(&self, path: &str) -> u32 {
        let count = self
            .entries
            .get(&path.trim().to_lowercase())
            .map_or(0, |(c, _, _)| *c);
        count.min(40).saturating_mul(20)
    }

    pub fn count(&self, path: &str) -> u32 {
        self.entries
            .get(&path.trim().to_lowercase())
            .map_or(0, |(c, _, _)| *c)
    }

    /// Returns up to `limit` most recently / frequently used paths for Launcher's Recent section.
    pub fn top_recent_paths(&self, limit: usize) -> Vec<String> {
        let mut rows: Vec<&(u32, u64, String)> = self.entries.values().collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
        rows.into_iter()
            .take(limit)
            .map(|(_, _, p)| p.clone())
            .collect()
    }
}

pub fn default_path() -> Option<PathBuf> {
    settings::default_path().and_then(|p| p.parent().map(|d| d.join("launcher_freq.tsv")))
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_persists_and_scores_frequency() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("launcher_freq.tsv");
        let mut freq = FreqMap::default();
        assert_eq!(freq.bonus(r"D:\Work\plan.md"), 0);
        freq.record(r"D:\Work\plan.md", 100);
        freq.record(r"d:\work\plan.md", 200);
        freq.save(&file).unwrap();

        let loaded = FreqMap::load(&file);
        assert_eq!(loaded.count(r"D:\Work\plan.md"), 2);
        assert_eq!(loaded.bonus(r"D:\Work\plan.md"), 40);
    }

    #[test]
    fn ignores_malformed_lines() {
        let parsed = FreqMap::parse("bad\n0\t10\tC:\\x\n5\t99\tD:\\App.lnk\n");
        assert_eq!(parsed.count(r"C:\x"), 0);
        assert_eq!(parsed.count(r"D:\App.lnk"), 5);
    }
}
