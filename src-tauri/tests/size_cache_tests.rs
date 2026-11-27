use luna_explorer_lib::error::AppError;
use luna_explorer_lib::fs::size::SizeEngine;
use luna_explorer_lib::fs::size_cache::{canonical_cache_key, CachedDirMetrics, DirSizeCache};
use luna_explorer_lib::model::{CancelToken, DirSizeBatch, SizeSource};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use tempfile::tempdir;

fn metrics(size: u64, files: u64, folders: u64) -> CachedDirMetrics {
    CachedDirMetrics {
        size,
        allocated: size.max(4096),
        files,
        folders,
    }
}

fn write_bytes(path: &Path, len: usize) {
    let mut f = File::create(path).expect("create test file");
    if len > 0 {
        f.write_all(&vec![b'a'; len]).expect("write test bytes");
    }
}

#[test]
fn canonical_key_normalizes_case_slashes_and_roots() {
    assert_eq!(
        canonical_cache_key(r"\\?\C:\Users\Tiếng Việt\Sub/"),
        r"\\?\c:\users\tiếng việt\sub"
    );
    assert_eq!(canonical_cache_key(r"\\?\C:\"), r"\\?\c:\");
    assert_eq!(canonical_cache_key(r"C:/Foo//Bar\"), r"c:\foo\bar");
    assert_eq!(canonical_cache_key(r"C:\"), r"c:\");
    assert_eq!(
        canonical_cache_key(r"\\?\UNC\Srv\Share\"),
        r"\\?\unc\srv\share"
    );
}

#[test]
fn invalidate_path_handles_descendants_boundaries_and_ancestors() {
    let mut cache = DirSizeCache::new(100);
    cache.insert_many([
        (r"c:\".into(), metrics(500, 5, 4)),
        (r"c:\foo".into(), metrics(200, 2, 1)),
        (r"c:\foo\sub".into(), metrics(100, 1, 0)),
        (r"c:\foobar".into(), metrics(300, 3, 0)),
        (r"c:\other".into(), metrics(50, 1, 0)),
    ]);

    cache.invalidate_path(r"C:\Foo\");

    assert!(cache.get(r"c:\").is_none());
    assert!(cache.get(r"c:\foo").is_none());
    assert!(cache.get(r"c:\foo\sub").is_none());
    assert_eq!(cache.get(r"c:\foobar"), Some(metrics(300, 3, 0)));
    assert_eq!(cache.get(r"c:\other"), Some(metrics(50, 1, 0)));
}

#[test]
fn check_manual_rescan_invalidates_only_on_repeat_same_key() {
    let mut cache = DirSizeCache::new(100);
    cache.insert_many([
        (r"\\?\c:\work".into(), metrics(200, 2, 1)),
        (r"\\?\c:\work\sub".into(), metrics(100, 1, 0)),
        (r"\\?\c:\keep".into(), metrics(50, 1, 0)),
    ]);

    assert!(!cache.check_manual_rescan(r"\\?\C:\Work"));
    assert!(cache.get(r"\\?\c:\work").is_some());

    assert!(cache.check_manual_rescan(r"\\?\C:\Work\"));
    assert!(cache.get(r"\\?\c:\work").is_none());
    assert!(cache.get(r"\\?\c:\work\sub").is_none());
    assert!(cache.get(r"\\?\c:\keep").is_some());

    assert!(!cache.check_manual_rescan(r"\\?\C:\Keep"));
    assert!(!cache.check_manual_rescan(r"\\?\C:\Work"));
}

#[test]
fn insert_many_clears_when_exceeding_max_entries() {
    let mut cache = DirSizeCache::new(2);
    cache.insert_many([
        (r"c:\a".into(), metrics(10, 1, 0)),
        (r"c:\b".into(), metrics(20, 1, 0)),
    ]);
    assert_eq!(cache.len(), 2);

    cache.insert_many([(r"c:\c".into(), metrics(30, 1, 0))]);
    assert_eq!(cache.len(), 1);
    assert!(cache.get(r"c:\a").is_none());
    assert_eq!(cache.get(r"c:\c"), Some(metrics(30, 1, 0)));
}

fn run_cached_scan(
    engine: &SizeEngine,
    path: &Path,
    request_id: u64,
) -> Result<Vec<DirSizeBatch>, AppError> {
    let token = CancelToken::new();
    let mut batches = Vec::new();
    engine.scan_with_cache_sync(&path.to_string_lossy(), request_id, &token, |b| {
        batches.push(b);
        Ok(())
    })?;
    Ok(batches)
}

#[test]
fn populates_and_serves_subdirectories_from_cache() {
    let root = tempdir().expect("tempdir");
    let sub_a = root.path().join("SubA");
    let nested = sub_a.join("Nested");
    fs::create_dir_all(&nested).expect("mkdir nested");
    write_bytes(&nested.join("payload.bin"), 4096);

    let engine = SizeEngine::new();
    let scan_batches = run_cached_scan(&engine, root.path(), 1).expect("first scan");
    let last = scan_batches.last().expect("last batch");
    assert!(last.done);
    assert_eq!(last.source, SizeSource::Scan);
    assert_eq!(last.total_size, 4096);
    assert!(engine.cache_len() >= 3);

    let hit_batches = run_cached_scan(&engine, &sub_a, 2).expect("cache hit scan");
    assert_eq!(hit_batches.len(), 1);
    assert!(hit_batches[0].done);
    assert_eq!(hit_batches[0].source, SizeSource::Cache);
    assert_eq!(hit_batches[0].total_size, 4096);
    assert_eq!(hit_batches[0].total_files, 1);
    assert_eq!(hit_batches[0].total_folders, 1);
    assert!(!hit_batches[0].items[0].scanning);
}

#[test]
fn invalidate_paths_preserves_unrelated_cached_siblings() {
    let root = tempdir().expect("tempdir");
    let sub_a = root.path().join("SubA");
    let sub_b = root.path().join("SubB");
    fs::create_dir_all(&sub_a).expect("mkdir sub_a");
    fs::create_dir_all(&sub_b).expect("mkdir sub_b");
    let file_a = sub_a.join("a.bin");
    write_bytes(&file_a, 256);
    write_bytes(&sub_b.join("b.bin"), 100);

    let engine = SizeEngine::new();
    run_cached_scan(&engine, root.path(), 1).expect("initial scan");
    engine.invalidate_paths(&[file_a.to_string_lossy().to_string()], None);

    let sub_a_after = run_cached_scan(&engine, &sub_a, 2).expect("sub_a invalidated");
    assert_eq!(sub_a_after[0].source, SizeSource::Scan);

    let sub_b_hits = run_cached_scan(&engine, &sub_b, 3).expect("sub_b cached");
    assert_eq!(sub_b_hits.len(), 1);
    assert_eq!(sub_b_hits[0].source, SizeSource::Cache);
    assert_eq!(sub_b_hits[0].total_size, 100);
}

#[test]
fn cancelled_scan_does_not_commit_partial_cache_entries() {
    let root = tempdir().expect("tempdir");
    for idx in 0..4 {
        let sub = root.path().join(format!("dir_{idx}"));
        fs::create_dir(&sub).expect("mkdir");
        write_bytes(&sub.join("data.bin"), 256);
    }

    let engine = SizeEngine::new();
    let token = CancelToken::new();
    let mut batches = Vec::new();
    let res = engine.scan_with_cache_sync(&root.path().to_string_lossy(), 7, &token, |batch| {
        batches.push(batch);
        token.cancel();
        Ok(())
    });
    assert!(res.is_ok());
    assert_eq!(batches.len(), 1);
    assert!(!batches[0].done);
    assert_eq!(engine.cache_len(), 0);
}
