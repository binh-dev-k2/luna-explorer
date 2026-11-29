//! Explorer-like ordering: folders first, natural (digit-aware), case-insensitive names.

use std::cmp::Ordering;

use crate::FileEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Name,
    Modified,
    Type,
    Size,
    Created,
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
            SortKey::Type => a.ext().cmp(&b.ext()),
            SortKey::Size => a.size.cmp(&b.size),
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
    use super::{natural_cmp, sort_entries, SortKey};
    use crate::FileEntry;
    use std::cmp::Ordering;

    fn e(name: &str, is_dir: bool, size: u64) -> FileEntry {
        FileEntry {
            name: name.into(),
            is_dir,
            size,
            modified: size,
            created: size,
            attrs: 0,
        }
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
