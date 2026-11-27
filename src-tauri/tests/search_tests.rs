use luna_explorer_lib::model::CancelToken;
use luna_explorer_lib::search::index::MftVolumeIndex;
use luna_explorer_lib::search::mft::ParsedMftRecord;
use luna_explorer_lib::search::query::{
    parse_search_query, search_dir_fallback, search_mft_index, search_with_mft_probe, CmpOp,
    DateFilter, SizeFilter, MAX_SEARCH_HITS,
};
use std::fs::{self, File};
use std::io::Write;
use std::process::Command;
use tempfile::tempdir;

fn make_rec(
    frn: u64,
    parent_frn: u64,
    name: &str,
    is_dir: bool,
    size: u64,
    modified: i64,
) -> ParsedMftRecord {
    ParsedMftRecord {
        frn,
        base_frn: 0,
        parent_frn,
        name: name.to_owned(),
        in_use: true,
        is_dir,
        is_reparse: false,
        is_cloud: false,
        size,
        allocated: size,
        modified,
        data_runs: Vec::new(),
    }
}

#[test]
fn parses_ext_size_date_and_fuzzy_tokens() {
    let q = parse_search_query("bao cao ext:PDF,docx size:>100mb size:<=2gb dm:today");
    assert_eq!(q.text, "bao cao");
    assert_eq!(q.exts, vec!["pdf".to_owned(), "docx".to_owned()]);
    assert_eq!(
        q.sizes,
        vec![
            SizeFilter {
                op: CmpOp::Gt,
                bytes: 100 * 1024 * 1024,
            },
            SizeFilter {
                op: CmpOp::Le,
                bytes: 2 * 1024 * 1024 * 1024,
            },
        ]
    );
    assert_eq!(q.dates, vec![DateFilter::Today]);

    let by_day = parse_search_query("dm:2026-05-10 ext:.rs");
    assert_eq!(by_day.exts, vec!["rs".to_owned()]);
    assert!(matches!(
        by_day.dates.first(),
        Some(DateFilter::OnDayMs(_, _))
    ));
}

#[test]
fn searches_mft_index_with_nucleo_fuzzy_filters_lazy_paths_and_500_cap() {
    let now_ms = 1_780_000_000_000i64;
    let mut records = vec![
        make_rec(5, 5, ".", true, 0, now_ms),
        make_rec(100, 5, "Docs", true, 0, now_ms),
        make_rec(
            101,
            100,
            "quarterly_report.pdf",
            false,
            200 * 1024 * 1024,
            now_ms,
        ),
        make_rec(102, 100, "small_note.pdf", false, 5 * 1024, now_ms),
        make_rec(
            103,
            100,
            "old_report.pdf",
            false,
            150 * 1024 * 1024,
            now_ms - 10 * 86_400_000,
        ),
    ];
    for i in 0..620u64 {
        records.push(make_rec(
            200 + i,
            100,
            &format!("bulk_item_{i:04}.txt"),
            false,
            128,
            now_ms,
        ));
    }
    let idx = MftVolumeIndex::build('C', records.len(), records.into_iter());
    let cancel = CancelToken::new();

    let filtered = parse_search_query("report ext:pdf size:>100mb dm:today");
    let hits = search_mft_index(&idx, &filtered, Some(r"\\?\C:\Docs"), now_ms, &cancel);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "quarterly_report.pdf");
    assert_eq!(hits[0].path, r"C:\Docs\quarterly_report.pdf");
    assert_eq!(hits[0].parent_dir, r"C:\Docs");

    let bulk = parse_search_query("bulk_item ext:txt");
    let capped = search_mft_index(&idx, &bulk, None, now_ms, &cancel);
    assert_eq!(capped.len(), MAX_SEARCH_HITS);
}

#[test]
fn fallback_search_handles_unicode_filters_skips_junctions_and_cancels() {
    let dir = tempdir().expect("tempdir");
    let sub = dir.path().join("Tài liệu");
    let outside = tempdir().expect("outside");
    fs::create_dir(&sub).expect("mkdir sub");
    fs::write(outside.path().join("outside_secret.pdf"), b"skip me").expect("write outside");

    let target = sub.join("Báo cáo tài chính.pdf");
    let mut f = File::create(&target).expect("create target");
    f.write_all(&vec![b'a'; 2048]).expect("write bytes");
    drop(f);
    fs::write(sub.join("notes.txt"), b"hello").expect("write txt");

    let link = dir.path().join("linked_outside");
    let status = Command::new("cmd")
        .args([
            "/C",
            "mklink",
            "/J",
            &link.to_string_lossy(),
            &outside.path().to_string_lossy(),
        ])
        .status()
        .expect("run mklink /J");
    assert!(status.success(), "mklink /J failed");

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_millis() as i64;
    let scope = dir.path().to_string_lossy().to_string();

    let q = parse_search_query("báo cáo ext:pdf size:>1kb");
    let hits = search_dir_fallback(&scope, &q, now_ms, &CancelToken::new()).expect("fallback");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "Báo cáo tài chính.pdf");
    assert_eq!(hits[0].ext, "pdf");

    let junction_q = parse_search_query("outside_secret");
    let j_hits =
        search_dir_fallback(&scope, &junction_q, now_ms, &CancelToken::new()).expect("junction");
    assert!(
        j_hits.is_empty(),
        "must not recurse into directory junctions"
    );

    let cancelled = CancelToken::new();
    cancelled.cancel();
    let c_hits = search_dir_fallback(&scope, &q, now_ms, &cancelled).expect("cancelled");
    assert!(c_hits.is_empty());
}

#[test]
fn unscoped_search_queries_all_ntfs_drives_and_falls_back_to_current_dir_with_admin_notice() {
    let now_ms = 1_780_000_000_000i64;
    let c_idx = MftVolumeIndex::build(
        'C',
        3,
        vec![
            make_rec(5, 5, ".", true, 0, now_ms),
            make_rec(100, 5, "alpha_report.pdf", false, 2048, now_ms),
        ]
        .into_iter(),
    );
    let d_idx = MftVolumeIndex::build(
        'D',
        3,
        vec![
            make_rec(5, 5, ".", true, 0, now_ms),
            make_rec(200, 5, "beta_report.pdf", false, 4096, now_ms),
        ]
        .into_iter(),
    );
    let q = parse_search_query("report ext:pdf");
    let cancel = CancelToken::new();
    let mut queried = Vec::new();

    let all_res = search_with_mft_probe(
        &q,
        None,
        None,
        &['C', 'D'],
        now_ms,
        &cancel,
        |drive, mft_scope| {
            queried.push(drive);
            assert!(mft_scope.is_none());
            match drive {
                'C' => Some(search_mft_index(&c_idx, &q, None, now_ms, &cancel)),
                'D' => Some(search_mft_index(&d_idx, &q, None, now_ms, &cancel)),
                _ => None,
            }
        },
    )
    .expect("all ntfs search");
    assert_eq!(queried, vec!['C', 'D']);
    assert!(!all_res.admin_required);
    assert_eq!(all_res.hits.len(), 2);

    let cur_dir = tempdir().expect("current dir");
    let sibling_dir = tempdir().expect("sibling dir");
    fs::write(cur_dir.path().join("local_report.pdf"), b"ok").expect("write local");
    fs::write(sibling_dir.path().join("other_report.pdf"), b"nope").expect("write sibling");
    let cur_str = cur_dir.path().to_string_lossy().to_string();

    let fallback_res = search_with_mft_probe(
        &q,
        None,
        Some(&cur_str),
        &['C', 'D'],
        now_ms,
        &cancel,
        |_drive, _scope| None,
    )
    .expect("fallback search");
    assert!(fallback_res.admin_required);
    assert_eq!(
        fallback_res.searched_scope.as_deref(),
        Some(cur_str.as_str())
    );
    assert_eq!(fallback_res.hits.len(), 1);
    assert_eq!(fallback_res.hits[0].name, "local_report.pdf");
}
