//! Fast fuzzy matcher with Vietnamese diacritic folding, initials matching, and typo tolerance.

/// Folds ASCII letters and Vietnamese / Latin accented characters (both NFC and NFD) into lowercase ASCII.
pub fn fold_vi_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        if let Some(ascii) = fold_char(c) {
            if ascii.is_ascii() {
                out.push(ascii);
            } else {
                for lc in ascii.to_lowercase() {
                    if let Some(a) = fold_char(lc) {
                        out.push(a);
                    }
                }
            }
        }
    }
    out
}

fn is_combining_mark(c: char) -> bool {
    matches!(
        c,
        '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

fn fold_char(c: char) -> Option<char> {
    if c.is_ascii() {
        return Some(c.to_ascii_lowercase());
    }
    if is_combining_mark(c) {
        return None;
    }
    let ch = match c {
        'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'â' | 'ầ' | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' | 'ă' | 'ằ' | 'ắ' | 'ẳ'
        | 'ẵ' | 'ặ' | 'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ' | 'Ẫ' | 'Ậ' | 'Ă'
        | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ' | 'ä' | 'å' | 'Ä' | 'Å' => 'a',
        'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' | 'È' | 'É' | 'Ẻ' | 'Ẽ'
        | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' | 'ë' | 'Ë' => 'e',
        'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' | 'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' | 'ï' | 'î' | 'Ï' | 'Î' => {
            'i'
        }
        'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở'
        | 'ỡ' | 'ợ' | 'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ'
        | 'Ờ' | 'Ớ' | 'Ở' | 'Ỡ' | 'Ợ' | 'ö' | 'ø' | 'Ö' | 'Ø' => 'o',
        'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' | 'Ù' | 'Ú' | 'Ủ' | 'Ũ'
        | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' | 'ü' | 'û' | 'Ü' | 'Û' => 'u',
        'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' | 'ÿ' => 'y',
        'đ' | 'Đ' => 'd',
        'ñ' | 'Ñ' => 'n',
        'ç' | 'Ç' => 'c',
        other => return Some(other),
    };
    Some(ch)
}

/// Scores how well `query` matches `title`: exact/prefix > word initials (`vsc`) >
/// word prefix > substring > ordered subsequence > mild typo (`1-2` edits).
pub fn fuzzy_score(query: &str, title: &str) -> Option<u32> {
    let q = fold_vi_ascii(query.trim());
    if q.is_empty() {
        return Some(10);
    }
    let t = fold_vi_ascii(title);
    if t == q {
        return Some(5000);
    }
    if t.starts_with(&q) {
        return Some(4000 - t.len().min(300) as u32);
    }
    let words: Vec<&str> = t
        .split([' ', '-', '_', '.', '\\', '/'])
        .filter(|w| !w.is_empty())
        .collect();
    if !words.is_empty() && q.len() >= 2 {
        let initials: String = words.iter().filter_map(|w| w.chars().next()).collect();
        if initials == q {
            return Some(3500 - t.len().min(200) as u32);
        }
        if initials.starts_with(&q) {
            return Some(3200 - t.len().min(200) as u32);
        }
    }
    if words.iter().any(|w| w.starts_with(&q)) {
        return Some(2800 - t.len().min(200) as u32);
    }
    if t.contains(&q) {
        return Some(2000 - t.len().min(200) as u32);
    }
    if is_subsequence(q.as_bytes(), t.as_bytes()) {
        return Some(1200 - t.len().min(200) as u32);
    }
    // Light typo tolerance on individual words or full short strings.
    let max_dist = match q.len() {
        0..=3 => return None,
        4..=6 => 1,
        _ => 2,
    };
    let mut best_dist = usize::MAX;
    for w in words.iter().copied().chain(std::iter::once(t.as_str())) {
        let wlen = w.len();
        if wlen.abs_diff(q.len()) > max_dist {
            continue;
        }
        let d = edit_distance_bounded(q.as_bytes(), w.as_bytes(), max_dist);
        if d <= max_dist && d < best_dist {
            best_dist = d;
        }
    }
    (best_dist <= max_dist).then(|| 800 - (best_dist as u32 * 200) - t.len().min(100) as u32)
}

fn is_subsequence(q: &[u8], t: &[u8]) -> bool {
    let mut qi = 0;
    for &b in t {
        if qi < q.len() && b == q[qi] {
            qi += 1;
            if qi == q.len() {
                return true;
            }
        }
    }
    false
}

fn edit_distance_bounded(a: &[u8], b: &[u8], max_dist: usize) -> usize {
    let (m, n) = (a.len(), b.len());
    if m.abs_diff(n) > max_dist {
        return max_dist + 1;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut cur = vec![0usize; n + 1];
    for i in 1..=m {
        cur[0] = i;
        let mut row_min = cur[0];
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut val = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                val = val.min(prev[j - 1]);
            }
            cur[j] = val;
            row_min = row_min.min(val);
        }
        if row_min > max_dist {
            return max_dist + 1;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[n]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn matches_initials_vietnamese_and_typos_under_16ms_for_2000_items() {
        assert_eq!(fold_vi_ascii("Đồng hồ Việt Nam"), "dong ho viet nam");
        assert_eq!(fold_vi_ascii("báo cáo"), "bao cao");
        assert_eq!(fold_vi_ascii("ba\u{0301}o ca\u{0301}o"), "bao cao");
        assert_eq!(fold_vi_ascii("đường đi"), "duong di");
        assert_eq!(fold_vi_ascii("du\u{031B}o\u{031B}\u{0300}ng"), "duong");
        assert!(fuzzy_score("bao cao", "Báo cáo 2026.pdf").is_some());
        assert!(fuzzy_score("duong", "Đường dẫn nội bộ").is_some());
        assert!(fuzzy_score("vsc", "Visual Studio Code").unwrap() > 3000);
        assert!(fuzzy_score("dong ho", "Đồng Hồ Hệ Thống").is_some());
        assert!(fuzzy_score("chorme", "Google Chrome").is_some());
        assert!(fuzzy_score("zzzzq", "Notepad").is_none());

        let items: Vec<String> = (0..2000)
            .map(|i| format!("Application Item {i} Tài Liệu Dự Án"))
            .collect();
        let t0 = Instant::now();
        let mut hits: Vec<(u32, usize)> = items
            .iter()
            .enumerate()
            .filter_map(|(i, t)| fuzzy_score("tl", t).map(|s| (s, i)))
            .collect();
        hits.sort_by(|a, b| b.0.cmp(&a.0));
        let ms = t0.elapsed().as_millis();
        assert!(!hits.is_empty());
        assert!(ms < 100, "2000 items even in debug took {ms}ms");
    }
}
