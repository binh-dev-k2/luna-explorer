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
fn tracks_bytes_in_memory_and_evicts_to_ninety_percent() {
    let dir = tempdir().unwrap();
    let cfg = ThumbDiskConfig::with_max_bytes(10_000);
    let a = img(1, 8); // 256 + 37 + 8 = 301 bytes per entry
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

    // Lower cap to 700 bytes (90% target = 630 bytes, fits 2 entries = ~602 bytes) and write D:\d.png -> trims oldest down <= 630.
    std::thread::sleep(std::time::Duration::from_millis(15));
    cfg.max_bytes.store(700, Ordering::Relaxed);
    write_cached(dir.path(), k(r"D:\d.png"), &a, &cfg);
    let trimmed = total_bytes(dir.path());
    assert!(
        trimmed <= 630,
        "trimmed={trimmed} should be <= 90% of 700 (630)"
    );
    assert_eq!(cfg.tracked_bytes.load(Ordering::Relaxed), trimmed);
    assert!(read_cached(dir.path(), k(r"D:\a.png")).is_none());
    assert!(read_cached(dir.path(), k(r"D:\d.png")).is_some());

    clear_dir(dir.path()).unwrap();
    cfg.set_tracked(0);
    assert_eq!(total_bytes(dir.path()), 0);
}
