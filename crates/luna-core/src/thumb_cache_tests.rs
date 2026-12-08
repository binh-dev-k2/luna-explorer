use super::*;
use tempfile::tempdir;

fn img(tag: u8, side: u32) -> Image {
    Image {
        width: side,
        height: side,
        pixels: vec![tag; (side * side * 4) as usize],
    }
}

#[test]
fn hits_validates_stamp_and_invalidates_on_change() {
    let dir = tempdir().unwrap();
    let cfg = ThumbDiskConfig::with_max_bytes(1024 * 1024);
    let im = img(42, 4);
    write_cached(
        dir.path(),
        ThumbKey {
            path: r"D:\Tmp\pic.png",
            modified: 100,
            file_size: 512,
            px: 96,
            want: Want::Thumb,
        },
        &im,
        &cfg,
    );
    assert_eq!(
        cfg.tracked_bytes.load(Ordering::Relaxed),
        total_bytes(dir.path())
    );
    assert_eq!(
        read_cached(
            dir.path(),
            ThumbKey {
                path: r"d:\tmp\pic.png",
                modified: 100,
                file_size: 512,
                px: 96,
                want: Want::Thumb,
            },
        ),
        Some(im)
    );
    assert!(read_cached(
        dir.path(),
        ThumbKey {
            path: r"D:\Tmp\pic.png",
            modified: 101,
            file_size: 512,
            px: 96,
            want: Want::Thumb,
        },
    )
    .is_none());
}

#[test]
fn reads_legacy_lth1_and_evicts_to_ninety_percent() {
    let dir = tempdir().unwrap();
    // Verify legacy LTH1 fallback still decodes.
    let mut legacy = Vec::new();
    legacy.extend_from_slice(b"LTH1");
    legacy.extend_from_slice(&1u64.to_le_bytes());
    legacy.extend_from_slice(&10u64.to_le_bytes());
    legacy.extend_from_slice(&96u32.to_le_bytes());
    legacy.push(1);
    legacy.extend_from_slice(&1u32.to_le_bytes());
    legacy.extend_from_slice(&1u32.to_le_bytes());
    let lp = r"d:\legacy.png";
    legacy.extend_from_slice(&(lp.len() as u32).to_le_bytes());
    legacy.extend_from_slice(lp.as_bytes());
    legacy.extend_from_slice(&[7, 8, 9, 255]);
    std::fs::write(entry_path(dir.path(), lp, 96, Want::Thumb), legacy).unwrap();
    assert_eq!(
        read_cached(
            dir.path(),
            ThumbKey {
                path: lp,
                modified: 1,
                file_size: 10,
                px: 96,
                want: Want::Thumb,
            }
        ),
        Some(Image {
            width: 1,
            height: 1,
            pixels: vec![7, 8, 9, 255]
        })
    );
    clear_dir(dir.path()).unwrap();

    let cfg = ThumbDiskConfig::with_max_bytes(10_000);
    let a = img(1, 8);
    let k = |p| ThumbKey {
        path: p,
        modified: 1,
        file_size: 10,
        px: 96,
        want: Want::Thumb,
    };
    write_cached(dir.path(), k(r"D:\a.png"), &a, &cfg);
    std::thread::sleep(std::time::Duration::from_millis(15));
    write_cached(dir.path(), k(r"D:\b.png"), &a, &cfg);
    std::thread::sleep(std::time::Duration::from_millis(15));
    write_cached(dir.path(), k(r"D:\c.png"), &a, &cfg);
    let after_three = total_bytes(dir.path());
    assert_eq!(cfg.tracked_bytes.load(Ordering::Relaxed), after_three);
    let single = fs::metadata(entry_path(dir.path(), r"d:\a.png", 96, Want::Thumb))
        .unwrap()
        .len();
    // Cap slightly below 3 compressed entries so eviction trims at least one entry below 90%.
    let cap = single * 2 + 20;
    std::thread::sleep(std::time::Duration::from_millis(15));
    cfg.max_bytes.store(cap, Ordering::Relaxed);
    write_cached(dir.path(), k(r"D:\d.png"), &a, &cfg);
    let trimmed = total_bytes(dir.path());
    assert!(trimmed <= (cap / 10) * 9 + single, "trimmed={trimmed}");
    assert_eq!(cfg.tracked_bytes.load(Ordering::Relaxed), trimmed);
    assert!(read_cached(dir.path(), k(r"D:\a.png")).is_none());
    assert!(read_cached(dir.path(), k(r"D:\d.png")).is_some());

    clear_dir(dir.path()).unwrap();
    cfg.set_tracked(0);
    assert_eq!(total_bytes(dir.path()), 0);
}

#[test]
fn opaque_uses_jpeg_and_corrupt_or_mismatched_cache_is_deleted() {
    let dir = tempdir().unwrap();
    let cfg = ThumbDiskConfig::with_max_bytes(1024 * 1024);
    let opaque = img(255, 8);
    let key = ThumbKey {
        path: r"D:\Tmp\opaque.jpg",
        modified: 123,
        file_size: 456,
        px: 96,
        want: Want::Thumb,
    };
    write_cached(dir.path(), key, &opaque, &cfg);
    let p = entry_path(dir.path(), &key.path.to_lowercase(), key.px, key.want);
    let raw = fs::read(&p).unwrap();
    assert_eq!(&raw[..4], MAGIC_LTH3);
    let decoded = read_cached(dir.path(), key).expect("decode jpeg cache");
    assert_eq!((decoded.width, decoded.height), (8, 8));

    // Wrong key -> deletes stale file
    let bad_key = ThumbKey {
        modified: 999,
        ..key
    };
    assert!(read_cached(dir.path(), bad_key).is_none());
    assert!(!p.exists(), "mismatched cache file must be removed");

    // Corrupt payload -> deletes file
    fs::write(&p, b"LTH3corruptpayload_0000000000000000000000000").unwrap();
    assert!(read_cached(dir.path(), key).is_none());
    assert!(!p.exists(), "corrupt cache file must be removed");
}
