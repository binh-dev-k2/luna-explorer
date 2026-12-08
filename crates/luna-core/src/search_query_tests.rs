use super::*;

#[test]
fn parses_plain_wildcard_and_regex_safely() {
    let plain = SearchQuery::parse("report").unwrap();
    assert!(plain.matches_name("Quarterly Report.pdf"));
    assert!(!plain.matches_name("summary.pdf"));

    let glob = SearchQuery::parse("*.rs").unwrap();
    assert!(glob.matches_name("main.rs"));
    assert!(glob.matches_name(r"src\app\main.RS"));
    assert!(!glob.matches_name("main.rst"));

    let qmark = SearchQuery::parse("log_??.txt").unwrap();
    assert!(qmark.matches_name("log_01.txt"));
    assert!(!qmark.matches_name("log_1.txt"));

    let re = SearchQuery::parse(r"re:^inv_\d{4}\.pdf$").unwrap();
    assert!(re.matches_name("inv_2025.pdf"));
    assert!(!re.matches_name("inv_25.pdf"));

    let bad = SearchQuery::parse("re:(unclosed").unwrap_err();
    assert!(!bad.contains('\n'), "error must be single-line: {bad:?}");
    assert!(bad.contains("unclosed"), "keeps regex description: {bad:?}");
    assert!(SearchQuery::parse("re:[").is_err());
    assert!(SearchQuery::parse("re:").is_err());
}

#[test]
fn groups_name_matches_before_other_matches() {
    let q = SearchQuery::parse("bill").unwrap();
    let entries = vec![
        FileEntry::new("old_bill.pdf".into(), false, 10, 0, 0, 0),
        FileEntry::new(r"docs\billing_2025.xlsx".into(), false, 20, 0, 0, 0),
        FileEntry::new("bill.txt".into(), false, 5, 0, 0, 0),
    ];
    let secs = partition_search_groups(&entries, &q);
    assert_eq!(secs.len(), 2);
    assert_eq!(secs[0].label, "Name matches");
    assert_eq!(secs[0].indices, vec![1, 2]);
    assert_eq!(secs[1].label, "Other matches");
    assert_eq!(secs[1].indices, vec![0]);
}

#[test]
fn exports_csv_and_txt_rows_cleanly() {
    let rows = vec![
        (r#"D:\a, "b"\file.txt"#.to_owned(), 42, 0),
        ("=CMD|'/C calc'!A0".to_owned(), 1, 0),
        ("+1+1".to_owned(), 2, 0),
        ("-2+3".to_owned(), 3, 0),
        ("@SUM(A1)".to_owned(), 4, 0),
        ("\ttab".to_owned(), 5, 0),
        ("\rcr".to_owned(), 6, 0),
    ];
    let csv = export_results(&rows, true);
    assert!(csv.starts_with("Path,Size,Modified\r\n"));
    assert!(csv.contains(r#""D:\a, ""b""\file.txt",42,"#));
    assert!(csv.contains("'=CMD|'/C calc'!A0,1,"));
    assert!(csv.contains("'+1+1,2,"));
    assert!(csv.contains("'-2+3,3,"));
    assert!(csv.contains("'@SUM(A1),4,"));
    assert!(csv.contains("'\ttab,5,"));
    assert!(csv.contains("\"'\rcr\",6,"));
    let txt = export_results(&rows, false);
    assert!(txt.starts_with("Path\tSize\tModified\r\n"));
}

#[test]
fn index_search_filters_by_real_windows_hidden_and_system_attributes() {
    use crate::ntfs_store::{IndexEntry, SearchIndex, VolumeIndex};
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
    };

    let dir = tempfile::tempdir().unwrap();
    let dot_visible = dir.path().join(".gitignore");
    let win_hidden = dir.path().join("secret.txt");
    let win_sys = dir.path().join("sysfile.txt");
    std::fs::write(&dot_visible, b"a").unwrap();
    std::fs::write(&win_hidden, b"b").unwrap();
    std::fs::write(&win_sys, b"c").unwrap();
    for (p, attr) in [
        (&win_hidden, FILE_ATTRIBUTE_HIDDEN),
        (&win_sys, FILE_ATTRIBUTE_SYSTEM),
    ] {
        let w = crate::path::to_wide_z(&p.to_string_lossy());
        // SAFETY: Applies Windows HIDDEN/SYSTEM test attributes in temp dir.
        let _ = unsafe { SetFileAttributesW(PCWSTR(w.as_ptr()), attr) };
    }
    let idx = SearchIndex {
        volumes: vec![VolumeIndex::new(
            dir.path().to_string_lossy().into_owned(),
            0,
            0,
            vec![
                IndexEntry {
                    file_ref: 1,
                    parent_ref: 5,
                    is_dir: false,
                    name: ".gitignore".into(),
                },
                IndexEntry {
                    file_ref: 2,
                    parent_ref: 5,
                    is_dir: false,
                    name: "secret.txt".into(),
                },
                IndexEntry {
                    file_ref: 3,
                    parent_ref: 5,
                    is_dir: false,
                    name: "sysfile.txt".into(),
                },
            ],
        )],
    };
    let q = SearchQuery::parse("e").unwrap();
    let cancel = CancelToken::default();
    let mut hidden_off = Vec::new();
    search_index_entries(&idx, &q, false, 100, &cancel, |b, _| hidden_off.extend(b));
    assert_eq!(hidden_off.len(), 1);
    assert!(hidden_off[0].name.ends_with(".gitignore"));

    let mut hidden_on = Vec::new();
    search_index_entries(&idx, &q, true, 100, &cancel, |b, _| hidden_on.extend(b));
    assert_eq!(hidden_on.len(), 3);
}

#[test]
fn matches_vietnamese_nfc_and_nfd_without_accents() {
    let q1 = SearchQuery::parse("bao cao").unwrap();
    assert!(q1.matches_name("Báo cáo quý 4.xlsx"));
    assert!(q1.matches_name("Ba\u{0301}o ca\u{0301}o NFD.docx"));
    assert!(q1.is_name_match("Báo cáo.txt"));

    let q2 = SearchQuery::parse("*duong*").unwrap();
    assert!(q2.matches_name("Đường dẫn.txt"));
    assert!(q2.matches_name("Du\u{031B}o\u{031B}\u{0300}ng di.md"));
}
