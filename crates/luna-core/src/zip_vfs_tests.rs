use super::*;

pub(crate) fn build_test_zip(entries: &[(&str, u32, u32, bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, comp, uncomp, is_dir) in entries {
        let local_off = out.len() as u32;
        out.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&comp.to_le_bytes());
        out.extend_from_slice(&uncomp.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());

        cd.extend_from_slice(&CD_SIG);
        cd.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0]);
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0x5421u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&comp.to_le_bytes());
        cd.extend_from_slice(&uncomp.to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        let attrs = if is_dir {
            FILE_ATTRIBUTE_DIRECTORY.0
        } else {
            0
        };
        cd.extend_from_slice(&attrs.to_le_bytes());
        cd.extend_from_slice(&local_off.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
    }
    let cd_off = out.len() as u32;
    let cd_len = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&EOCD_SIG);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_zip64_test_zip(name: &str, comp: u64, uncomp: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let local_off = out.len() as u32;
    out.extend_from_slice(&[
        0x50, 0x4B, 0x03, 0x04, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(name.as_bytes());

    let mut extra = Vec::new();
    extra.extend_from_slice(&0x0001u16.to_le_bytes());
    extra.extend_from_slice(&16u16.to_le_bytes());
    extra.extend_from_slice(&uncomp.to_le_bytes());
    extra.extend_from_slice(&comp.to_le_bytes());

    let mut cd = Vec::new();
    cd.extend_from_slice(&CD_SIG);
    cd.extend_from_slice(&[45, 0, 45, 0, 0, 0, 0, 0]);
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0x5421u16.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    cd.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
    cd.extend_from_slice(&(extra.len() as u16).to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(&local_off.to_le_bytes());
    cd.extend_from_slice(name.as_bytes());
    cd.extend_from_slice(&extra);

    let cd_off = out.len() as u64;
    let cd_len = cd.len() as u64;
    out.extend_from_slice(&cd);

    let z64_eocd_off = out.len() as u64;
    out.extend_from_slice(&ZIP64_EOCD_SIG);
    out.extend_from_slice(&44u64.to_le_bytes());
    out.extend_from_slice(&45u16.to_le_bytes());
    out.extend_from_slice(&45u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&1u64.to_le_bytes());
    out.extend_from_slice(&1u64.to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());

    out.extend_from_slice(&ZIP64_LOC_SIG);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&z64_eocd_off.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());

    out.extend_from_slice(&EOCD_SIG);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[test]
fn lists_virtual_folders_and_splits_zip_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let zip = tmp.path().join("sample.zip");
    let bytes = build_test_zip(&[
        ("docs/sub/note.txt", 10, 10, false),
        ("readme.md", 5, 5, false),
    ]);
    std::fs::write(&zip, bytes).unwrap();
    let zp = zip.to_string_lossy().into_owned();
    assert_eq!(split_zip_path(&zp), Some((zp.clone(), String::new())));
    assert_eq!(
        split_zip_path(&format!(r"{zp}\docs\sub")),
        Some((zp.clone(), "docs/sub".into()))
    );
    let root = list_dir(&zp, "").unwrap();
    assert_eq!(root.len(), 2);
    let sub = list_dir(&zp, "docs").unwrap();
    assert_eq!(sub.len(), 1);
    assert!(sub[0].is_dir && sub[0].name == "sub");
}

#[test]
fn reads_zip64_eocd_and_blocks_zip_slip_and_zip_bomb() {
    let tmp = tempfile::tempdir().unwrap();
    let z64 = tmp.path().join("z64.zip");
    std::fs::write(&z64, build_zip64_test_zip("big/data.bin", 1234, 5678)).unwrap();
    let recs = read_records(&z64.to_string_lossy()).unwrap();
    assert_eq!(recs.len(), 1);
    assert_eq!(recs[0].path, "big/data.bin");
    assert_eq!(recs[0].size, 5678);
    assert_eq!(recs[0].compressed, 1234);

    let slip = tmp.path().join("slip.zip");
    std::fs::write(&slip, build_test_zip(&[("../evil.txt", 4, 4, false)])).unwrap();
    assert!(read_records(&slip.to_string_lossy()).is_err());

    let bomb = tmp.path().join("bomb.zip");
    std::fs::write(
        &bomb,
        build_test_zip(&[("huge.bin", 100, 50 * 1024 * 1024, false)]),
    )
    .unwrap();
    assert!(read_records(&bomb.to_string_lossy()).is_err());
    assert_eq!(sanitize_entry_path("C:\\evil.txt"), None);
}
