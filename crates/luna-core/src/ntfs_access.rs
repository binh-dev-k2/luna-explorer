//! Cached permission checks so NTFS MFT search results never expose files in folders
//! the current user cannot list.

use std::collections::HashMap;
use std::path::Path;

const MAX_CACHE_DIRS: usize = 8192;

#[derive(Default, Debug)]
pub struct DirAccessCache {
    cache: HashMap<String, bool>,
}

impl DirAccessCache {
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    /// Returns `true` if the current user can list `item_path`'s parent directory.
    pub fn can_list_parent(&mut self, item_path: &str) -> bool {
        self.can_list_with(item_path, |dir| std::fs::read_dir(dir).is_ok())
    }

    /// Cached check parameterized over directory-read probe (for deterministic unit testing).
    pub fn can_list_with(&mut self, item_path: &str, probe: impl FnOnce(&Path) -> bool) -> bool {
        let Some(parent) = Path::new(item_path).parent() else {
            return true;
        };
        let key_raw = parent.to_string_lossy();
        if key_raw.is_empty() {
            return true;
        }
        let key = key_raw.to_ascii_lowercase();
        if let Some(&allowed) = self.cache.get(&key) {
            return allowed;
        }
        if self.cache.len() >= MAX_CACHE_DIRS {
            self.cache.clear();
        }
        let allowed = probe(parent);
        self.cache.insert(key, allowed);
        allowed
    }
}

#[cfg(test)]
mod tests {
    use super::DirAccessCache;
    use std::cell::Cell;

    #[test]
    fn caches_parent_directory_permission_decisions() {
        let mut cache = DirAccessCache::default();
        let calls = Cell::new(0);
        let probe = |dir: &std::path::Path| {
            calls.set(calls.get() + 1);
            !dir.to_string_lossy().contains("OtherUser")
        };

        assert!(cache.can_list_with(r"C:\Users\Me\a.txt", probe));
        assert!(cache.can_list_with(r"c:\users\me\b.txt", probe));
        assert_eq!(
            calls.get(),
            1,
            "cache hit must avoid extra filesystem check"
        );

        assert!(!cache.can_list_with(r"C:\Users\OtherUser\secret.txt", probe));
        assert!(!cache.can_list_with(r"C:\Users\OtherUser\second.txt", probe));
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn real_dir_probe_handles_accessible_and_missing_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("ok.txt");
        let missing = tmp.path().join("missing_sub").join("no.txt");
        let mut cache = DirAccessCache::default();
        assert!(cache.can_list_parent(&file.to_string_lossy()));
        assert!(!cache.can_list_parent(&missing.to_string_lossy()));
    }
}
