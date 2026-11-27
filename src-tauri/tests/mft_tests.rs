use luna_explorer_lib::model::CancelToken;
use luna_explorer_lib::search::index::MftVolumeIndex;
use luna_explorer_lib::search::mft::{
    apply_fixup, decode_data_runs, parse_mft_record, DataRun, ParsedMftRecord,
};
use luna_explorer_lib::search::usn::{MftManager, MftQueryResult};

fn wrap_resident(attr_type: u32, payload: &[u8]) -> Vec<u8> {
    let total = (24 + payload.len() + 7) & !7;
    let mut out = vec![0u8; total];
    out[0..4].copy_from_slice(&attr_type.to_le_bytes());
    out[4..8].copy_from_slice(&(total as u32).to_le_bytes());
    out[16..20].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    out[20..22].copy_from_slice(&24u16.to_le_bytes());
    out[24..24 + payload.len()].copy_from_slice(payload);
    out
}

fn attr_std_info(attrs: u32) -> Vec<u8> {
    let mut val = vec![0u8; 48];
    val[32..36].copy_from_slice(&attrs.to_le_bytes());
    wrap_resident(0x10, &val)
}

fn attr_file_name(parent_frn: u64, name: &str, ns: u8, attrs: u32) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut val = vec![0u8; 66 + units.len() * 2];
    val[0..8].copy_from_slice(&parent_frn.to_le_bytes());
    val[56..60].copy_from_slice(&attrs.to_le_bytes());
    val[64] = units.len() as u8;
    val[65] = ns;
    for (i, u) in units.iter().enumerate() {
        val[66 + i * 2..68 + i * 2].copy_from_slice(&u.to_le_bytes());
    }
    wrap_resident(0x30, &val)
}

fn attr_nonres_data(size: u64, alloc: u64, comp_alloc: Option<u64>, runs: &[u8]) -> Vec<u8> {
    let map_off = if comp_alloc.is_some() {
        72usize
    } else {
        64usize
    };
    let total = (map_off + runs.len() + 7) & !7;
    let mut out = vec![0u8; total];
    out[0..4].copy_from_slice(&0x80u32.to_le_bytes());
    out[4..8].copy_from_slice(&(total as u32).to_le_bytes());
    out[8] = 1;
    out[12..14].copy_from_slice(
        &(if comp_alloc.is_some() {
            0x0001u16
        } else {
            0u16
        })
        .to_le_bytes(),
    );
    out[32..34].copy_from_slice(&(map_off as u16).to_le_bytes());
    out[34..36].copy_from_slice(&(if comp_alloc.is_some() { 4u16 } else { 0u16 }).to_le_bytes());
    out[40..48].copy_from_slice(&alloc.to_le_bytes());
    out[48..56].copy_from_slice(&size.to_le_bytes());
    if let Some(ca) = comp_alloc {
        out[64..72].copy_from_slice(&ca.to_le_bytes());
    }
    out[map_off..map_off + runs.len()].copy_from_slice(runs);
    out
}

fn build_raw_record(in_use: bool, is_dir: bool, base_frn: u64, attrs: &[Vec<u8>]) -> Vec<u8> {
    let mut rec = vec![0u8; 1024];
    rec[0..4].copy_from_slice(b"FILE");
    rec[4..6].copy_from_slice(&48u16.to_le_bytes());
    rec[6..8].copy_from_slice(&3u16.to_le_bytes());
    rec[20..22].copy_from_slice(&56u16.to_le_bytes());
    let flags = (u16::from(in_use)) | (u16::from(is_dir) << 1);
    rec[22..24].copy_from_slice(&flags.to_le_bytes());
    rec[32..40].copy_from_slice(&base_frn.to_le_bytes());
    let mut off = 56usize;
    for a in attrs {
        rec[off..off + a.len()].copy_from_slice(a);
        off += a.len();
    }
    rec[off..off + 4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    rec
}

fn rec_item(
    frn: u64,
    parent_frn: u64,
    name: &str,
    is_dir: bool,
    is_reparse: bool,
    size: u64,
    allocated: u64,
) -> ParsedMftRecord {
    ParsedMftRecord {
        frn,
        base_frn: 0,
        parent_frn,
        name: name.into(),
        in_use: true,
        is_dir,
        is_reparse,
        is_cloud: false,
        size,
        allocated,
        modified: 0,
        data_runs: Vec::new(),
    }
}

#[test]
fn apply_fixup_validates_and_restores_sector_tails() {
    let mut rec = vec![0u8; 1024];
    rec[0..4].copy_from_slice(b"FILE");
    rec[4..6].copy_from_slice(&48u16.to_le_bytes());
    rec[6..8].copy_from_slice(&3u16.to_le_bytes());
    rec[48..54].copy_from_slice(&[0xAA, 0xBB, 0x11, 0x22, 0x33, 0x44]);
    rec[510..512].copy_from_slice(&[0xAA, 0xBB]);
    rec[1022..1024].copy_from_slice(&[0xAA, 0xBB]);
    assert!(apply_fixup(&mut rec, 512));
    assert_eq!(&rec[510..512], &[0x11, 0x22]);
    assert_eq!(&rec[1022..1024], &[0x33, 0x44]);

    rec[1022..1024].copy_from_slice(&[0x99, 0xBB]);
    assert!(!apply_fixup(&mut rec, 512));
    assert!(!apply_fixup(&mut rec, 256));
    rec[6..8].copy_from_slice(&1u16.to_le_bytes());
    assert!(!apply_fixup(&mut rec, 512));
}

#[test]
fn decode_data_runs_handles_signed_deltas_and_sparse_runs() {
    let stream = [
        0x11, 10, 100, // len=10, delta=+100 -> lcn=100
        0x01, 5, // sparse len=5 (skipped, lcn stays 100)
        0x11, 4, 0xEC, // len=4, delta=-20 -> lcn=80
        0x21, 16, 0xC8, 0x00, // len=16, delta=+200 -> lcn=280
        0x00,
    ];
    let runs = decode_data_runs(&stream);
    assert_eq!(
        runs,
        vec![
            DataRun {
                lcn: 100,
                cluster_count: 10
            },
            DataRun {
                lcn: 80,
                cluster_count: 4
            },
            DataRun {
                lcn: 280,
                cluster_count: 16
            },
        ]
    );
    assert!(decode_data_runs(&[0x44, 0x01]).is_empty());
}

#[test]
fn parse_mft_record_handles_resident_nonresident_compressed_and_cloud() {
    let res_rec = build_raw_record(
        true,
        false,
        0,
        &[
            attr_file_name(5, "tiny.txt", 1, 0),
            wrap_resident(0x80, b"hello"),
        ],
    );
    let p_res = parse_mft_record(&res_rec, 20).expect("resident");
    assert_eq!(
        (p_res.frn, p_res.size, p_res.allocated, p_res.name.as_str()),
        (20, 5, 0, "tiny.txt")
    );

    let runs = [0x11u8, 2, 50, 0x00];
    let mft_rec = build_raw_record(
        true,
        false,
        0,
        &[
            attr_file_name(5, "$MFT", 3, 0),
            attr_nonres_data(8192, 8192, None, &runs),
        ],
    );
    let p_mft = parse_mft_record(&mft_rec, 0).expect("frn 0");
    assert_eq!(
        p_mft.data_runs,
        vec![DataRun {
            lcn: 50,
            cluster_count: 2
        }]
    );

    let comp_rec = build_raw_record(
        true,
        false,
        0,
        &[
            attr_file_name(5, "comp.bin", 1, 0),
            attr_nonres_data(100_000, 131_072, Some(16_384), &runs),
        ],
    );
    let p_comp = parse_mft_record(&comp_rec, 21).expect("compressed");
    assert_eq!((p_comp.size, p_comp.allocated), (100_000, 16_384));
    assert!(p_comp.data_runs.is_empty());

    let cloud_rec = build_raw_record(
        true,
        false,
        0,
        &[
            attr_std_info(0x0040_0000),
            attr_file_name(5, "cloud.pdf", 1, 0),
            attr_nonres_data(50_000, 53_248, None, &runs),
        ],
    );
    let p_cloud = parse_mft_record(&cloud_rec, 22).expect("cloud");
    assert!((p_cloud.is_cloud) && p_cloud.size == 50_000 && p_cloud.allocated == 0);
}

#[test]
fn parse_mft_record_prefers_win32_unicode_name_and_extension_base() {
    let raw = build_raw_record(
        true,
        false,
        123,
        &[
            attr_std_info(0x0400),
            attr_file_name(5, "TAILIE~1.XLS", 2, 0),
            attr_file_name(5, "Tài liệu 2026 — Báo cáo.xlsx", 1, 0),
        ],
    );
    let parsed = parse_mft_record(&raw, 0x0003_0000_0000_0099).expect("parsed");
    assert_eq!(parsed.frn, 0x99);
    assert_eq!(parsed.base_frn, 123);
    assert!(parsed.is_reparse);
    assert_eq!(parsed.name, "Tài liệu 2026 — Báo cáo.xlsx");
    assert!(parse_mft_record(b"BAD!", 1).is_none());
}

#[test]
fn mft_index_builds_merges_extensions_filters_meta_and_skips_reparse() {
    let mut ext = rec_item(50, 5, "", false, false, 9000, 12288);
    ext.base_frn = 20;
    let records = vec![
        rec_item(0, 5, "$MFT", false, false, 999_999, 999_999),
        rec_item(5, 5, ".", true, false, 0, 0),
        rec_item(11, 5, "$Extend", true, false, 0, 0),
        rec_item(19, 11, "$UsnJrnl", false, false, 888_888, 888_888),
        rec_item(20, 5, "big.iso", false, false, 0, 0),
        ext,
        rec_item(21, 5, "Thư mục Tiếng Việt", true, false, 0, 0),
        rec_item(22, 21, "Ghi chú.md", false, false, 1000, 4096),
        rec_item(23, 5, "Junction", true, true, 0, 0),
        rec_item(24, 23, "inside_junction.bin", false, false, 77_777, 81_920),
    ];
    let idx = MftVolumeIndex::build('c', 64, records.into_iter());
    let root = idx.query_dir(r"\\?\C:\").expect("root hit");
    assert_eq!(
        (
            root.total_size,
            root.total_allocated,
            root.total_files,
            root.total_folders
        ),
        (10_000, 16_384, 2, 2)
    );
    assert_eq!(root.items.len(), 3);
    let sub = idx
        .query_dir(r"\\?\c:\THƯ MỤC TIẾNG VIỆT\")
        .expect("case-insensitive unicode");
    assert_eq!(
        (
            sub.total_size,
            sub.total_allocated,
            sub.total_files,
            sub.total_folders
        ),
        (1000, 4096, 1, 0)
    );
    assert!(idx.query_dir(r"\\?\C:\Junction").is_none());
    assert!(idx.query_dir(r"\\?\D:\").is_none());
}

#[test]
fn mft_index_incremental_updates_create_grow_move_and_delete() {
    let records = vec![
        rec_item(5, 5, ".", true, false, 0, 0),
        rec_item(20, 5, "DirA", true, false, 0, 0),
        rec_item(21, 5, "DirB", true, false, 0, 0),
        rec_item(30, 20, "f1.bin", false, false, 100, 4096),
    ];
    let mut idx = MftVolumeIndex::build('C', 32, records.into_iter());
    idx.apply_record_update(
        30,
        Some(rec_item(30, 20, "f1.bin", false, false, 5000, 8192)),
    );
    assert_eq!(idx.query_dir(r"\\?\C:\DirA").expect("a").total_size, 5000);

    idx.apply_batch_updates(vec![
        (
            31,
            Some(rec_item(31, 22, "f2.bin", false, false, 250, 4096)),
        ),
        (22, Some(rec_item(22, 20, "Sub", true, false, 0, 0))),
    ]);
    let root_after_create = idx.query_dir(r"\\?\C:\").expect("root");
    assert_eq!(
        (
            root_after_create.total_size,
            root_after_create.total_allocated,
            root_after_create.total_files,
            root_after_create.total_folders
        ),
        (5250, 12_288, 2, 3)
    );

    idx.apply_record_update(22, Some(rec_item(22, 21, "Sub", true, false, 0, 0)));
    assert_eq!(idx.query_dir(r"\\?\C:\DirA").expect("a").total_folders, 0);
    assert_eq!(
        (
            idx.query_dir(r"\\?\C:\DirB").expect("b").total_size,
            idx.query_dir(r"\\?\C:\DirB").expect("b").total_folders
        ),
        (250, 1)
    );

    idx.apply_record_update(30, None);
    let mut dead = rec_item(22, 21, "Sub", true, false, 0, 0);
    dead.in_use = false;
    idx.apply_record_update(22, Some(dead));
    let root_end = idx.query_dir(r"\\?\C:\").expect("root end");
    assert_eq!(
        (
            root_end.total_size,
            root_end.total_allocated,
            root_end.total_files,
            root_end.total_folders
        ),
        (0, 0, 0, 2)
    );

    idx.apply_record_update(22, Some(rec_item(22, 20, "Reused", true, false, 0, 0)));
    assert_eq!(
        idx.query_dir(r"\\?\C:\DirA\Reused")
            .expect("reused")
            .total_size,
        0
    );
}

#[test]
fn mft_manager_handles_unc_and_cancelled_queries_cleanly() {
    let mgr = MftManager::new();
    let cancel = CancelToken::new();
    assert_eq!(
        mgr.query_or_start(r"\\?\UNC\server\share", &cancel, false),
        MftQueryResult::Fallback
    );
    cancel.cancel();
    assert_eq!(
        mgr.query_or_start(r"\\?\C:\", &cancel, false),
        MftQueryResult::Cancelled
    );
    mgr.notify_paths_changed(&[r"\\?\UNC\server\share".into(), r"Z:\missing".into()]);
}
