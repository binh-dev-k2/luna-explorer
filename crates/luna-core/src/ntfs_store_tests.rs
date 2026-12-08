use super::*;

fn ie(file_ref: u64, parent_ref: u64, is_dir: bool, name: &str) -> IndexEntry {
    IndexEntry {
        file_ref,
        parent_ref,
        is_dir,
        name: name.into(),
    }
}

fn up(file_ref: u64, usn: i64, parent_ref: u64, is_dir: bool, name: &str) -> UsnDelta {
    UsnDelta {
        file_ref,
        usn,
        kind: UsnDeltaKind::Upsert {
            parent_ref,
            is_dir,
            name: name.into(),
        },
    }
}

#[test]
fn resolves_paths_and_searches_case_insensitively() {
    let entries = vec![
        ie(10, ROOT_REF, true, "Projects"),
        ie(11, 10, false, "Annual_Report.pdf"),
        ie(12, ROOT_REF, false, "$Mft"),
    ];
    let idx = SearchIndex {
        volumes: vec![VolumeIndex::new("D:", 99, 1234, entries)],
    };
    let hits = idx.search("report", 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, r"D:\Projects\Annual_Report.pdf");
    assert!(idx.search("mft", 10).is_empty());
}

#[test]
fn applies_usn_create_rename_delete_and_binary_round_trip() {
    let mut vol = VolumeIndex::new("C:", 7, 100, Vec::new());
    vol.apply_deltas(&[
        up(20, 110, ROOT_REF, true, "Work"),
        up(21, 120, 20, false, "draft.txt"),
        up(21, 130, 20, false, "final.txt"),
    ]);
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("search.idx");
    SearchIndex { volumes: vec![vol] }.save(&path).unwrap();
    let loaded = SearchIndex::load(&path).unwrap();
    let hits = loaded.search("final", 5);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, r"C:\Work\final.txt");
    assert_eq!(loaded.volumes[0].next_usn, 130);

    let mut v2 = loaded.volumes[0].clone();
    v2.apply_deltas(&[UsnDelta {
        file_ref: 21,
        usn: 140,
        kind: UsnDeltaKind::Delete,
    }]);
    assert!(SearchIndex { volumes: vec![v2] }
        .search("final", 5)
        .is_empty());
    assert_eq!(SearchIndex::decode(b"BAD!"), None);
}

#[test]
fn filtered_search_skips_forbidden_parents_before_applying_limit() {
    let entries = vec![
        ie(10, ROOT_REF, true, "OtherUser"),
        ie(11, 10, false, "report_secret.txt"),
        ie(12, ROOT_REF, true, "Me"),
        ie(13, 12, false, "report_public.txt"),
    ];
    let idx = SearchIndex {
        volumes: vec![VolumeIndex::new("C:", 1, 1, entries)],
    };
    let hits = idx.search_filtered("report", 1, |p| !p.contains("OtherUser"));
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, r"C:\Me\report_public.txt");
    assert!(idx.memory_bytes() > 0);

    let vi_idx = SearchIndex {
        volumes: vec![VolumeIndex::new(
            "D:",
            1,
            1,
            vec![
                ie(10, ROOT_REF, false, "Báo cáo 2026.pdf"),
                ie(11, ROOT_REF, false, "Ba\u{0301}o ca\u{0301}o NFD.txt"),
                ie(12, ROOT_REF, false, "Đường nội bộ.md"),
            ],
        )],
    };
    assert_eq!(vi_idx.search("bao cao", 10).len(), 2);
    assert_eq!(vi_idx.search("duong", 10).len(), 1);
}
