use super::*;

#[test]
fn picks_smallest_preview_ge_needed_and_skips_under_320() {
    let cands = vec![
        PreviewCandidate {
            offset: 100,
            len: 5000,
            width: 160,
            height: 120,
        },
        PreviewCandidate {
            offset: 200,
            len: 15000,
            width: 480,
            height: 320,
        },
        PreviewCandidate {
            offset: 300,
            len: 45000,
            width: 1616,
            height: 1080,
        },
    ];
    // For 128px thumb: 160x120 is skipped (<320px), picks 480x320 (smallest >= 320).
    let p1 = pick_smallest_candidate(&cands, 128).unwrap();
    assert_eq!(p1.offset, 200);
    // For 800px preview: skips 480 (<800), picks 1616x1080.
    let p2 = pick_smallest_candidate(&cands, 800).unwrap();
    assert_eq!(p2.offset, 300);
    // None large enough:
    assert!(pick_smallest_candidate(&cands, 4000).is_none());
}

#[test]
fn parses_synthetic_tiff_raw_ifd_preview_without_reading_bulk() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("sample.dng");
    // Minimal TIFF header + IFD0 pointing to a tiny embedded JPEG-sized blob at offset 128.
    let mut data = vec![0u8; 2560];
    data[0..4].copy_from_slice(b"II\x2A\x00");
    data[4..8].copy_from_slice(&8u32.to_le_bytes()); // IFD0 at 8
    data[8..10].copy_from_slice(&4u16.to_le_bytes()); // 4 entries
    let mut write_e = |idx: usize, tag: u16, ty: u16, cnt: u32, val: u32| {
        let o = 10 + idx * 12;
        data[o..o + 2].copy_from_slice(&tag.to_le_bytes());
        data[o + 2..o + 4].copy_from_slice(&ty.to_le_bytes());
        data[o + 4..o + 8].copy_from_slice(&cnt.to_le_bytes());
        data[o + 8..o + 12].copy_from_slice(&val.to_le_bytes());
    };
    write_e(0, 0x0100, 4, 1, 640);
    write_e(1, 0x0101, 4, 1, 480);
    write_e(2, 0x0201, 4, 1, 128);
    write_e(3, 0x0202, 4, 1, 1500);
    data[128..130].copy_from_slice(&[0xFF, 0xD8]);
    std::fs::write(&p, &data).unwrap();
    let mut f = File::open(&p).unwrap();
    let (orient, cands) = scan_tiff_embedded(&mut f, data.len() as u64).unwrap();
    assert_eq!(orient, 1);
    assert_eq!(cands.len(), 1);
    assert_eq!(
        (cands[0].offset, cands[0].len, cands[0].width),
        (128, 1500, 640)
    );
}
