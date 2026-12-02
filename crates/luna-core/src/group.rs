//! Pure grouping helpers for Details and Grid views: by type, modified date bucket or size.

use std::collections::BTreeMap;

use crate::{format, FileEntry};

/// Grouping mode selected from the status bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GroupBy {
    #[default]
    None,
    Type,
    Date,
    Size,
}

impl GroupBy {
    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Type,
            Self::Type => Self::Date,
            Self::Date => Self::Size,
            Self::Size => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Type => "Type",
            Self::Date => "Date modified",
            Self::Size => "Size",
        }
    }
}

/// One grouped section referencing indices into the caller's entry slice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupSection {
    pub key: String,
    pub label: String,
    pub indices: Vec<usize>,
}

/// Local midnight (start of today) as a raw Windows FILETIME.
pub fn local_today_start_filetime() -> u64 {
    // SAFETY: `GetLocalTime` writes to a stack-local `SYSTEMTIME`.
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let since_midnight =
        (u64::from(st.wHour) * 3600 + u64::from(st.wMinute) * 60 + u64::from(st.wSecond))
            * 10_000_000
            + u64::from(st.wMilliseconds) * 10_000;
    format::now_filetime().saturating_sub(since_midnight)
}

const TICKS_PER_DAY: u64 = 86_400 * 10_000_000;
const KB: u64 = 1024;
const MB: u64 = 1024 * 1024;

fn bucket_for(entry: &FileEntry, by: GroupBy, today_start_ft: u64) -> (u8, String, String, String) {
    match by {
        GroupBy::None => (0, String::new(), String::new(), String::new()),
        GroupBy::Type => {
            if entry.is_dir {
                (0, String::new(), "type:dirs".into(), "Folders".into())
            } else {
                let label = format::type_label(entry);
                let sort_k = label.to_lowercase();
                (1, sort_k.clone(), format!("type:{sort_k}"), label)
            }
        }
        GroupBy::Date => {
            let yesterday = today_start_ft.saturating_sub(TICKS_PER_DAY);
            let week = today_start_ft.saturating_sub(7 * TICKS_PER_DAY);
            if entry.modified >= today_start_ft {
                (0, String::new(), "date:today".into(), "Today".into())
            } else if entry.modified >= yesterday {
                (
                    1,
                    String::new(),
                    "date:yesterday".into(),
                    "Yesterday".into(),
                )
            } else if entry.modified >= week {
                (2, String::new(), "date:week".into(), "This week".into())
            } else {
                (3, String::new(), "date:older".into(), "Older".into())
            }
        }
        GroupBy::Size => {
            if entry.is_dir {
                (0, String::new(), "size:dirs".into(), "Folders".into())
            } else if entry.size == 0 {
                (1, String::new(), "size:empty".into(), "Empty (0 B)".into())
            } else if entry.size < 100 * KB {
                (
                    2,
                    String::new(),
                    "size:small".into(),
                    "Small (< 100 KB)".into(),
                )
            } else if entry.size < 10 * MB {
                (
                    3,
                    String::new(),
                    "size:medium".into(),
                    "Medium (100 KB - 10 MB)".into(),
                )
            } else if entry.size < 100 * MB {
                (
                    4,
                    String::new(),
                    "size:large".into(),
                    "Large (10 MB - 100 MB)".into(),
                )
            } else {
                (
                    5,
                    String::new(),
                    "size:huge".into(),
                    "Huge (> 100 MB)".into(),
                )
            }
        }
    }
}

/// Partitions `entries` into ordered sections, keeping the relative order inside each group.
pub fn partition(entries: &[FileEntry], by: GroupBy, today_start_ft: u64) -> Vec<GroupSection> {
    if by == GroupBy::None {
        return Vec::new();
    }
    let mut map: BTreeMap<(u8, String, String), (String, Vec<usize>)> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        let (order, tie, key, label) = bucket_for(e, by, today_start_ft);
        map.entry((order, tie, key))
            .or_insert_with(|| (label, Vec::new()))
            .1
            .push(i);
    }
    map.into_iter()
        .map(|((_, _, key), (label, indices))| GroupSection {
            key,
            label,
            indices,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{partition, GroupBy, MB, TICKS_PER_DAY};
    use crate::FileEntry;

    fn item(name: &str, is_dir: bool, size: u64, modified: u64) -> FileEntry {
        FileEntry {
            name: name.into(),
            size,
            modified,
            created: modified,
            attrs: if is_dir { 0x10 } else { 0x20 },
            is_dir,
        }
    }

    #[test]
    fn groups_by_type_date_and_size_and_preserves_order() {
        let today = 1_000_000 * TICKS_PER_DAY;
        let entries = vec![
            item("src", true, 0, today + 5),
            item("b.txt", false, 50, today - 1),
            item("a.txt", false, 5 * MB, today + 10),
            item("big.bin", false, 150 * MB, today - 4 * TICKS_PER_DAY),
            item("empty.dat", false, 0, today - 20 * TICKS_PER_DAY),
            item("mid.dat", false, 20 * MB, today + 1),
        ];
        assert!(partition(&entries, GroupBy::None, today).is_empty());

        let by_type = partition(&entries, GroupBy::Type, today);
        let labels: Vec<&str> = by_type.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(labels, vec!["Folders", "BIN File", "DAT File", "TXT File"]);
        assert_eq!(by_type[3].indices, vec![1, 2], "order inside group kept");

        let by_date = partition(&entries, GroupBy::Date, today);
        let dlabels: Vec<&str> = by_date.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(dlabels, vec!["Today", "Yesterday", "This week", "Older"]);
        assert_eq!(by_date[0].indices, vec![0, 2, 5]);
        assert_eq!(by_date[1].indices, vec![1]);
        assert_eq!(by_date[2].indices, vec![3]);
        assert_eq!(by_date[3].indices, vec![4]);

        let by_size = partition(&entries, GroupBy::Size, today);
        let slabels: Vec<&str> = by_size.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(
            slabels,
            vec![
                "Folders",
                "Empty (0 B)",
                "Small (< 100 KB)",
                "Medium (100 KB - 10 MB)",
                "Large (10 MB - 100 MB)",
                "Huge (> 100 MB)"
            ]
        );
    }

    #[test]
    fn group_by_cycles_in_order() {
        let g = GroupBy::None.next();
        assert_eq!(g, GroupBy::Type);
        assert_eq!(g.next(), GroupBy::Date);
        assert_eq!(g.next().next(), GroupBy::Size);
        assert_eq!(g.next().next().next(), GroupBy::None);
    }
}
