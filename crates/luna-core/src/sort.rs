//! Explorer-like ordering: folders first, natural (digit-aware), case-insensitive names.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::list::CloudState;
use crate::FileEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Name,
    Modified,
    Type,
    Size,
    Created,
    Tag,
    SyncStatus,
}

/// Precomputes `sort_rank: u32` off the UI thread packing folder bit, tag rank, cloud sync rank,
/// and 21-bit prefix key so UI/re-sort avoids tag-map lookups and redundant allocations.
pub fn precompute_sort_ranks(entries: &mut [FileEntry], tag_ranks: &HashMap<String, u8>) {
    for e in entries {
        let dir_bit = if e.is_dir { 0u32 } else { 1u32 };
        let tag_r = if tag_ranks.is_empty() {
            255u32
        } else {
            u32::from(
                tag_ranks
                    .get(&e.name.to_lowercase())
                    .copied()
                    .unwrap_or(255),
            )
        };
        let sync_r = match e.cloud_state() {
            CloudState::AlwaysPinned => 0u32,
            CloudState::None => 1u32,
            CloudState::CloudOnly => 2u32,
        };
        let mut prefix = 0u32;
        for (idx, b) in e
            .name
            .bytes()
            .take(3)
            .map(|c| u32::from(c.to_ascii_lowercase() & 0x7F))
            .enumerate()
        {
            prefix |= b << (14 - idx * 7);
        }
        e.sort_rank = (dir_bit << 31) | (tag_r << 23) | (sync_r << 21) | prefix;
    }
}

/// Sorts in place. Folders always stay before files regardless of direction.
pub fn sort_entries(entries: &mut [FileEntry], key: SortKey, descending: bool) {
    entries.sort_by(|a, b| {
        let group = b.is_dir.cmp(&a.is_dir);
        if group != Ordering::Equal {
            return group;
        }
        let ord = match key {
            SortKey::Name => Ordering::Equal,
            SortKey::Modified => a.modified.cmp(&b.modified),
            SortKey::Created => a.created.cmp(&b.created),
            SortKey::Type => a.ext().cmp(b.ext()),
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Tag => ((a.sort_rank >> 23) & 0xFF)
                .cmp(&((b.sort_rank >> 23) & 0xFF))
                .then_with(|| a.sort_rank.cmp(&b.sort_rank)),
            SortKey::SyncStatus => ((a.sort_rank >> 21) & 3)
                .cmp(&((b.sort_rank >> 21) & 3))
                .then_with(|| a.sort_rank.cmp(&b.sort_rank)),
        }
        .then_with(|| natural_cmp(&a.name, &b.name));
        if descending {
            ord.reverse()
        } else {
            ord
        }
    });
}

/// Case-insensitive comparison treating digit runs as numbers ("file2" < "file10").
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let na = take_number(&mut ai);
                let nb = take_number(&mut bi);
                let ord = na
                    .trim_start_matches('0')
                    .len()
                    .cmp(&nb.trim_start_matches('0').len())
                    .then_with(|| na.trim_start_matches('0').cmp(nb.trim_start_matches('0')));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(ca), Some(cb)) => {
                let ord = ca.to_lowercase().cmp(cb.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

fn take_number(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        s.push(c);
        it.next();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::{natural_cmp, precompute_sort_ranks, sort_entries, SortKey};
    use crate::FileEntry;
    use std::cmp::Ordering;
    use std::collections::HashMap;

    fn e(name: &str, is_dir: bool, size: u64) -> FileEntry {
        FileEntry::new(name.into(), is_dir, size, size, size, 0)
    }

    #[test]
    fn precomputes_tag_and_sync_sort_ranks() {
        let mut tags = HashMap::new();
        tags.insert("pinned.txt".to_owned(), 1u8);
        let mut v = vec![
            FileEntry::new("cloud.txt".into(), false, 1, 1, 1, 0x0010_0000),
            FileEntry::new("pinned.txt".into(), false, 1, 1, 1, 0x0008_0000),
            FileEntry::new("dir".into(), true, 0, 0, 0, 0x10),
        ];
        precompute_sort_ranks(&mut v, &tags);
        sort_entries(&mut v, SortKey::Tag, false);
        assert_eq!(
            v.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
            vec!["dir", "pinned.txt", "cloud.txt"]
        );
        sort_entries(&mut v, SortKey::SyncStatus, false);
        assert_eq!(
            v.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
            vec!["dir", "pinned.txt", "cloud.txt"]
        );
    }

    #[test]
    fn natural_ordering() {
        assert_eq!(natural_cmp("file2", "file10"), Ordering::Less);
        assert_eq!(
            natural_cmp("File", "file"),
            Ordering::Less.min(natural_cmp("File", "file"))
        );
        assert_eq!(natural_cmp("a", "B"), Ordering::Less);
        assert_eq!(natural_cmp("x007", "x7a"), Ordering::Less);
    }

    #[test]
    fn folders_first_then_key() {
        let mut v = vec![
            e("b.txt", false, 5),
            e("Z", true, 0),
            e("a10.txt", false, 1),
            e("a2.txt", false, 9),
            e("A", true, 0),
        ];
        sort_entries(&mut v, SortKey::Name, false);
        let names: Vec<&str> = v.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, vec!["A", "Z", "a2.txt", "a10.txt", "b.txt"]);
        sort_entries(&mut v, SortKey::Size, true);
        let names: Vec<&str> = v.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, vec!["Z", "A", "a2.txt", "b.txt", "a10.txt"]);
    }
}
