//! Per-folder remembered Sort/Group-by and View preferences (`folder_prefs.dat`, LRU <= 2000).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::layout::View;
use luna_core::file_category::FilterSpec;
use luna_core::group::GroupBy;
use luna_core::settings;
use luna_core::sort::SortKey;

pub const MAX_ENTRIES: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderPref {
    pub sort: Option<(SortKey, bool)>,
    pub group_by: Option<GroupBy>,
    pub view: Option<View>,
    pub filter: Option<FilterSpec>,
    seq: u64,
}

#[derive(Default)]
pub struct FolderPrefs {
    entries: HashMap<String, FolderPref>,
    next_seq: u64,
}

pub fn default_path() -> Option<PathBuf> {
    settings::data_dir().map(|d| d.join("folder_prefs.dat"))
}

pub fn normalize_key(path: &str) -> String {
    let trimmed = path.trim();
    let mut s = trimmed.to_lowercase();
    while s.len() > 3 && (s.ends_with('\\') || s.ends_with('/')) {
        s.pop();
    }
    s
}

fn sort_to_str(s: SortKey) -> &'static str {
    match s {
        SortKey::Name => "name",
        SortKey::Modified => "modified",
        SortKey::Type => "type",
        SortKey::Size => "size",
        SortKey::Created => "created",
        SortKey::Tag => "tag",
        SortKey::SyncStatus => "sync",
    }
}

fn str_to_sort(s: &str) -> Option<SortKey> {
    Some(match s {
        "name" => SortKey::Name,
        "modified" => SortKey::Modified,
        "type" => SortKey::Type,
        "size" => SortKey::Size,
        "created" => SortKey::Created,
        "tag" => SortKey::Tag,
        "sync" => SortKey::SyncStatus,
        _ => return None,
    })
}

fn group_to_str(g: GroupBy) -> &'static str {
    match g {
        GroupBy::None => "none",
        GroupBy::Type => "type",
        GroupBy::Date => "date",
        GroupBy::Size => "size",
    }
}

fn str_to_group(s: &str) -> Option<GroupBy> {
    Some(match s {
        "none" => GroupBy::None,
        "type" => GroupBy::Type,
        "date" => GroupBy::Date,
        "size" => GroupBy::Size,
        _ => return None,
    })
}

fn view_to_str(v: View) -> &'static str {
    match v {
        View::Details => "details",
        View::Grid => "grid",
        View::Columns => "columns",
    }
}

fn str_to_view(s: &str) -> Option<View> {
    Some(match s {
        "details" => View::Details,
        "grid" => View::Grid,
        "columns" => View::Columns,
        _ => return None,
    })
}

impl FolderPrefs {
    pub fn load_default() -> Self {
        default_path()
            .as_deref()
            .map(Self::load)
            .unwrap_or_default()
    }

    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Self {
        let mut prefs = Self::default();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            // Format: v1 = seq|sort,desc|group|view|path, v2 = seq|sort,desc|group|view|filter|path
            let parts: Vec<&str> = line.split('|').collect();
            let (seq_col, sort_col, group_col, view_col, filter_col, raw_path) =
                match parts.as_slice() {
                    [seq, s, g, v, p] => (*seq, *s, *g, *v, "", *p),
                    [seq, s, g, v, f, p] => (*seq, *s, *g, *v, *f, *p),
                    _ => continue,
                };
            let Some(seq) = seq_col.parse::<u64>().ok() else {
                continue;
            };
            let key = normalize_key(raw_path);
            if key.is_empty() {
                continue;
            }
            let sort = sort_col.split_once(',').and_then(|(k, d)| {
                let sk = str_to_sort(k)?;
                Some((sk, d == "1"))
            });
            let group_by = str_to_group(group_col);
            let view = str_to_view(view_col);
            let filter = {
                let f = FilterSpec::from_compact(filter_col);
                (!f.is_empty()).then_some(f)
            };
            if sort.is_none() && group_by.is_none() && view.is_none() && filter.is_none() {
                continue;
            }
            prefs.next_seq = prefs.next_seq.max(seq + 1);
            prefs.entries.insert(
                key,
                FolderPref {
                    sort,
                    group_by,
                    view,
                    filter,
                    seq,
                },
            );
        }
        prefs.evict_to(MAX_ENTRIES);
        prefs
    }

    pub fn to_text(&self) -> String {
        let mut items: Vec<(&String, &FolderPref)> = self.entries.iter().collect();
        items.sort_by(|a, b| b.1.seq.cmp(&a.1.seq));
        let mut out = String::new();
        for (path, pref) in items {
            let s = pref
                .sort
                .map(|(k, d)| format!("{},{}", sort_to_str(k), u8::from(d)))
                .unwrap_or_default();
            let g = pref.group_by.map(group_to_str).unwrap_or_default();
            let v = pref.view.map(view_to_str).unwrap_or_default();
            if let Some(f) = pref.filter.as_ref().filter(|f| !f.is_empty()) {
                out.push_str(&format!(
                    "{}|{s}|{g}|{v}|{}|{path}\n",
                    pref.seq,
                    f.to_compact()
                ));
            } else {
                out.push_str(&format!("{}|{s}|{g}|{v}|{path}\n", pref.seq));
            }
        }
        out
    }

    pub fn save_default(&self) {
        if let Some(p) = default_path() {
            let _ = self.save(&p);
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut tmp = path.as_os_str().to_os_string();
        tmp.push(".tmp");
        let tmp_path = PathBuf::from(tmp);
        std::fs::write(&tmp_path, self.to_text())?;
        std::fs::rename(tmp_path, path)
    }

    pub fn get(&mut self, path: &str) -> Option<FolderPref> {
        let key = normalize_key(path);
        let p = self.entries.get_mut(&key)?;
        p.seq = self.next_seq;
        self.next_seq += 1;
        Some(p.clone())
    }

    pub fn peek_filter(&self, path: &str) -> Option<FilterSpec> {
        let key = normalize_key(path);
        self.entries.get(&key).and_then(|p| p.filter.clone())
    }

    pub fn set_filter(&mut self, path: &str, filter: Option<FilterSpec>) {
        let clean = filter.filter(|f| !f.is_empty());
        if clean.is_none() {
            let key = normalize_key(path);
            if let Some(e) = self.entries.get_mut(&key) {
                e.filter = None;
                if e.sort.is_none() && e.group_by.is_none() && e.view.is_none() {
                    self.entries.remove(&key);
                }
            }
            return;
        }
        self.upsert_with(path, MAX_ENTRIES, |p| {
            p.filter = clean;
        });
    }

    pub fn set_sort_group(
        &mut self,
        path: &str,
        sort: SortKey,
        descending: bool,
        group_by: GroupBy,
    ) {
        self.upsert_with(path, MAX_ENTRIES, |p| {
            p.sort = Some((sort, descending));
            p.group_by = Some(group_by);
        });
    }

    pub fn set_view(&mut self, path: &str, view: View) {
        self.upsert_with(path, MAX_ENTRIES, |p| {
            p.view = Some(view);
        });
    }

    fn upsert_with(&mut self, path: &str, cap: usize, f: impl FnOnce(&mut FolderPref)) {
        let key = normalize_key(path);
        if key.is_empty() {
            return;
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        let entry = self.entries.entry(key).or_insert(FolderPref {
            sort: None,
            group_by: None,
            view: None,
            filter: None,
            seq,
        });
        entry.seq = seq;
        f(entry);
        self.evict_to(cap);
    }

    fn evict_to(&mut self, cap: usize) {
        while self.entries.len() > cap {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, p)| p.seq)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    self.entries.remove(&k);
                }
                None => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn normalizes_and_round_trips_preferences() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("folder_prefs.dat");
        let mut prefs = FolderPrefs::default();
        prefs.set_sort_group(r"D:\Tmp\Work\", SortKey::Size, true, GroupBy::Type);
        prefs.set_view(r"d:\tmp\work", View::Grid);
        let mut f = FilterSpec::default();
        f.toggle_category(luna_core::file_category::FileCategory::Fonts);
        prefs.set_filter(r"d:\tmp\work", Some(f.clone()));
        prefs.save(&path).unwrap();

        let mut loaded = FolderPrefs::load(&path);
        let got = loaded.get(r"D:\TMP\WORK").unwrap();
        assert_eq!(got.sort, Some((SortKey::Size, true)));
        assert_eq!(got.group_by, Some(GroupBy::Type));
        assert_eq!(got.view, Some(View::Grid));
        assert_eq!(got.filter, Some(f));
        assert!(loaded.get(r"D:\Tmp\Unvisited").is_none());
    }

    #[test]
    fn evicts_least_recently_used_entry() {
        let mut prefs = FolderPrefs::default();
        prefs.upsert_with(r"D:\a", 2, |p| p.view = Some(View::Grid));
        prefs.upsert_with(r"D:\b", 2, |p| p.view = Some(View::Columns));
        // Touch `D:\a` so `D:\b` becomes LRU.
        assert!(prefs.get(r"D:\a").is_some());
        prefs.upsert_with(r"D:\c", 2, |p| p.view = Some(View::Details));
        assert!(prefs.get(r"D:\a").is_some());
        assert!(prefs.get(r"D:\b").is_none());
        assert!(prefs.get(r"D:\c").is_some());
    }
}
