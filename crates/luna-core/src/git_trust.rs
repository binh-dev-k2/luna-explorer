//! Per-repository Git status trust decisions (`%LOCALAPPDATA%\Luna\git_trust.tsv`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::settings::data_dir;
use crate::CoreError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustDecision {
    Trusted,
    Declined,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitTrustStore {
    entries: HashMap<String, (TrustDecision, String)>,
}

impl GitTrustStore {
    pub fn default_path() -> Option<PathBuf> {
        data_dir().map(|d| d.join("git_trust.tsv"))
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    pub fn parse(text: &str) -> Self {
        let mut entries = HashMap::new();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((state, path)) = line.split_once('\t') else {
                continue;
            };
            let decision = match state.trim() {
                "trusted" => TrustDecision::Trusted,
                "declined" => TrustDecision::Declined,
                _ => continue,
            };
            let norm = norm_key(path);
            if !norm.is_empty() {
                entries.insert(norm, (decision, path.trim().to_owned()));
            }
        }
        Self { entries }
    }

    pub fn to_text(&self) -> String {
        let mut rows: Vec<_> = self.entries.values().collect();
        rows.sort_by(|a, b| a.1.cmp(&b.1));
        rows.into_iter()
            .map(|(d, p)| {
                let s = match d {
                    TrustDecision::Trusted => "trusted",
                    TrustDecision::Declined => "declined",
                };
                format!("{s}\t{p}\n")
            })
            .collect()
    }

    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        let shown = path.to_string_lossy().into_owned();
        let io = |_| CoreError::InvalidPath(shown.clone());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.to_text()).map_err(io)?;
        std::fs::rename(&tmp, path).map_err(io)
    }

    pub fn get(&self, repo_root: &Path) -> Option<TrustDecision> {
        self.entries
            .get(&norm_key(&repo_root.to_string_lossy()))
            .map(|(d, _)| *d)
    }

    pub fn set(&mut self, repo_root: &Path, decision: TrustDecision) {
        let raw = repo_root
            .to_string_lossy()
            .trim_end_matches('\\')
            .to_owned();
        let key = norm_key(&raw);
        if !key.is_empty() {
            self.entries.insert(key, (decision, raw));
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

fn norm_key(p: &str) -> String {
    p.trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_trust_and_declined_repos() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("git_trust.tsv");
        let mut store = GitTrustStore::default();
        store.set(Path::new(r"D:\Code\Luna\"), TrustDecision::Trusted);
        store.set(Path::new(r"D:\Untrusted\Repo"), TrustDecision::Declined);
        store.save(&file).unwrap();

        let loaded = GitTrustStore::load(&file);
        assert_eq!(
            loaded.get(Path::new(r"d:\code\luna")),
            Some(TrustDecision::Trusted)
        );
        assert_eq!(
            loaded.get(Path::new(r"D:\Untrusted\Repo")),
            Some(TrustDecision::Declined)
        );
        assert_eq!(loaded.get(Path::new(r"D:\Other")), None);
    }
}
