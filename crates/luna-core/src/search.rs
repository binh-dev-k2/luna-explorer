//! Recursive name search below a folder. Walks breadth-first (nearby matches come first),
//! skips reparse points (junction loops) and reports matches in batches. Result names are
//! paths relative to the root, so `path::join(root, name)` is the full path.

use std::collections::VecDeque;

use crate::list::{stream_dir, CancelToken, FileEntry};
use crate::CoreError;

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
/// Matches sent at most this far apart, so the list fills in while the walk goes on.
const FLUSH_EVERY: usize = 64;

/// Searches below `root` for names containing `query` (case-insensitive). `on_batch` gets
/// matches and `done = true` once at the end. Stops after `max` matches or on cancel.
pub fn search_tree<F>(
    root: &str,
    query: &str,
    include_hidden: bool,
    max: usize,
    cancel: &CancelToken,
    mut on_batch: F,
) -> Result<(), CoreError>
where
    F: FnMut(Vec<FileEntry>, bool),
{
    let compiled =
        crate::search_query::SearchQuery::parse(query).map_err(CoreError::InvalidPath)?;
    let mut queue: VecDeque<String> = VecDeque::from([String::new()]);
    let mut found = Vec::new();
    let mut total = 0usize;
    let mut first = true;
    while let Some(rel) = queue.pop_front() {
        if cancel.is_cancelled() {
            return Ok(());
        }
        let dir = if rel.is_empty() {
            root.to_owned()
        } else {
            crate::path::join(root, &rel)
        };
        let mut listed = Vec::new();
        let result = stream_dir(&dir, 1024, cancel, |batch, _| listed.extend(batch));
        match result {
            // The root must be readable; unreadable subfolders are simply skipped.
            Err(e) if first => return Err(e),
            Err(_) => continue,
            Ok(()) => {}
        }
        first = false;
        for e in listed {
            let hidden = e.attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0;
            if hidden && !include_hidden {
                continue;
            }
            let name = if rel.is_empty() {
                e.name.clone()
            } else {
                format!("{rel}\\{}", e.name)
            };
            if e.is_dir && e.attrs & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                queue.push_back(name.clone());
            }
            if compiled.matches_name(&e.name) {
                found.push(FileEntry { name, ..e });
                total += 1;
                if total >= max {
                    on_batch(found, true);
                    return Ok(());
                }
            }
        }
        if found.len() >= FLUSH_EVERY {
            on_batch(std::mem::take(&mut found), false);
        }
    }
    on_batch(found, true);
    Ok(())
}

/// What a folder holds, counted recursively.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub bytes: u64,
    pub files: u64,
    pub folders: u64,
}

/// Adds up everything below `root` (junctions are not followed). `progress` gets the running
/// total after each folder; the final total is returned. Unreadable subfolders are skipped.
pub fn folder_size<F>(root: &str, cancel: &CancelToken, mut progress: F) -> Result<Tally, CoreError>
where
    F: FnMut(Tally),
{
    let mut queue: VecDeque<String> = VecDeque::from([root.to_owned()]);
    let mut tally = Tally::default();
    let mut first = true;
    while let Some(dir) = queue.pop_front() {
        if cancel.is_cancelled() {
            return Ok(tally);
        }
        let mut listed = Vec::new();
        match stream_dir(&dir, 1024, cancel, |batch, _| listed.extend(batch)) {
            Err(e) if first => return Err(e),
            Err(_) => continue,
            Ok(()) => {}
        }
        first = false;
        for e in listed {
            if e.is_dir {
                tally.folders += 1;
                if e.attrs & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                    queue.push_back(crate::path::join(&dir, &e.name));
                }
            } else {
                tally.files += 1;
                tally.bytes += e.size;
            }
        }
        progress(tally);
    }
    Ok(tally)
}

#[cfg(test)]
mod tests {
    use super::{folder_size, search_tree, Tally};

    #[test]
    fn folder_size_counts_everything_below() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a").join("b")).unwrap();
        std::fs::write(dir.path().join("x.bin"), [0u8; 100]).unwrap();
        std::fs::write(dir.path().join("a").join("b").join("y.bin"), [0u8; 50]).unwrap();
        let mut calls = 0;
        let t = folder_size(
            dir.path().to_str().unwrap(),
            &CancelToken::default(),
            |_| calls += 1,
        )
        .unwrap();
        assert_eq!(
            t,
            Tally {
                bytes: 150,
                files: 2,
                folders: 2
            }
        );
        assert_eq!(calls, 3, "one report per folder");
    }
    use crate::list::CancelToken;

    #[test]
    fn finds_nested_matches_with_relative_names() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("a").join("deep")).unwrap();
        std::fs::write(root.join("Report.txt"), "x").unwrap();
        std::fs::write(root.join("a").join("deep").join("old report.md"), "x").unwrap();
        std::fs::write(root.join("a").join("other.txt"), "x").unwrap();
        let mut names = Vec::new();
        let mut done = 0;
        search_tree(
            root.to_str().unwrap(),
            "REPORT",
            false,
            100,
            &CancelToken::default(),
            |b, d| {
                names.extend(b.into_iter().map(|e| e.name));
                done += usize::from(d);
            },
        )
        .unwrap();
        assert_eq!(names, ["Report.txt", r"a\deep\old report.md"]);
        assert_eq!(done, 1);
    }

    #[test]
    fn stops_at_the_limit_and_on_missing_root() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..5 {
            std::fs::write(dir.path().join(format!("f{i}.txt")), "x").unwrap();
        }
        let mut n = 0;
        let token = CancelToken::default();
        search_tree(
            dir.path().to_str().unwrap(),
            "f",
            false,
            3,
            &token,
            |b, _| n += b.len(),
        )
        .unwrap();
        assert_eq!(n, 3);
        assert!(search_tree(r"Z:\nope\none", "x", false, 3, &token, |_, _| {}).is_err());
    }
}
