use luna_explorer_lib::error::AppError;
use luna_explorer_lib::fs::ops::{run_file_op, validate_new_name};
use luna_explorer_lib::model::FileOpKind;
use luna_explorer_lib::shell::icon::{encode_base64, get_icons, IconCache};
use luna_explorer_lib::shell::sta::StaRunner;
use std::fs::{self, File};
use std::sync::Mutex;
use std::time::Duration;
use tempfile::tempdir;

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("tokio runtime")
}

#[test]
fn lru_cache_evicts_least_recently_used_entry() {
    let mut cache = IconCache::new(2);
    cache.insert("a".to_owned(), "va".to_owned());
    cache.insert("b".to_owned(), "vb".to_owned());
    assert_eq!(cache.get("a").as_deref(), Some("va"));
    cache.insert("c".to_owned(), "vc".to_owned());

    assert_eq!(cache.len(), 2);
    assert_eq!(cache.get("b"), None);
    assert_eq!(cache.get("a").as_deref(), Some("va"));
    assert_eq!(cache.get("c").as_deref(), Some("vc"));
}

#[test]
fn base64_encodes_rfc4648_test_vectors() {
    assert_eq!(encode_base64(b""), "");
    assert_eq!(encode_base64(b"f"), "Zg==");
    assert_eq!(encode_base64(b"fo"), "Zm8=");
    assert_eq!(encode_base64(b"foo"), "Zm9v");
    assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
    assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
    assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
}

#[test]
fn sta_runner_executes_on_dedicated_thread_and_recovers_after_timeout() {
    let runtime = rt();
    let sta = StaRunner::spawn();
    let caller_id = std::thread::current().id();

    let worker_id = runtime
        .block_on(
            sta.run_with_timeout("thread_check", Duration::from_secs(2), || {
                Ok(std::thread::current().id())
            }),
        )
        .expect("worker thread id");
    assert_ne!(worker_id, caller_id);

    let err = runtime
        .block_on(
            sta.run_with_timeout("hang_sim", Duration::from_millis(50), || {
                std::thread::sleep(Duration::from_millis(200));
                Ok(())
            }),
        )
        .expect_err("expected timeout");
    assert!(matches!(err, AppError::Timeout(_)));

    let recovered = runtime
        .block_on(sta.run_with_timeout("recover_check", Duration::from_secs(2), || Ok(99u32)))
        .expect("recovered after timeout");
    assert_eq!(recovered, 99);
}

#[test]
fn get_icons_returns_valid_png_data_urls_and_uses_cache() {
    let runtime = rt();
    let sta = StaRunner::spawn();
    let cache = Mutex::new(IconCache::new(2000));
    let keys = vec![
        "__dir__".to_owned(),
        "ext:txt".to_owned(),
        "ext:exe".to_owned(),
        "ext:txt".to_owned(),
    ];

    let first = runtime
        .block_on(get_icons(keys.clone(), &sta, &cache))
        .expect("fetch icons");
    assert_eq!(first.len(), 3);
    for key in ["__dir__", "ext:txt", "ext:exe"] {
        let url = first.get(key).expect("icon entry");
        assert!(
            url.starts_with("data:image/png;base64,"),
            "bad url for {key}"
        );
        assert!(url.len() > 64, "empty icon data for {key}");
    }
    assert_eq!(cache.lock().expect("lock").len(), 3);

    let second = runtime
        .block_on(get_icons(vec!["ext:txt".to_owned()], &sta, &cache))
        .expect("cached fetch");
    assert_eq!(second.get("ext:txt"), first.get("ext:txt"));
}

#[test]
fn validate_new_name_rejects_invalid_windows_names() {
    for bad in [
        "", "   ", ".", "..", "a/b", "a\\b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b",
        "bad.", "bad ",
    ] {
        assert!(
            matches!(validate_new_name(bad), Err(AppError::InvalidName(_))),
            "expected InvalidName for {bad:?}"
        );
    }
    assert_eq!(
        validate_new_name("Báo cáo 2026.txt").expect("valid"),
        "Báo cáo 2026.txt"
    );
}

#[test]
fn file_op_renames_and_deletes_in_temp_directory() {
    let runtime = rt();
    let sta = StaRunner::spawn();
    let dir = tempdir().expect("tempdir");
    let src = dir.path().join("original.txt");
    File::create(&src).expect("create temp file");

    let new_name = "Tệp đã đổi tên.txt";
    runtime
        .block_on(run_file_op(
            FileOpKind::Rename,
            vec![src.to_string_lossy().to_string()],
            Some(new_name.to_owned()),
            &sta,
        ))
        .expect("rename temp file");

    let renamed = dir.path().join(new_name);
    assert!(!src.exists());
    assert!(renamed.exists());

    let sub = dir.path().join("nested");
    fs::create_dir(&sub).expect("create subdir");
    runtime
        .block_on(run_file_op(
            FileOpKind::Delete,
            vec![
                renamed.to_string_lossy().to_string(),
                sub.to_string_lossy().to_string(),
            ],
            None,
            &sta,
        ))
        .expect("delete temp items");
    assert!(!renamed.exists());
    assert!(!sub.exists());
}

#[test]
fn file_op_requires_valid_dest_for_phase3_kinds() {
    let runtime = rt();
    let sta = StaRunner::spawn();
    for kind in [FileOpKind::Copy, FileOpKind::Move, FileOpKind::Mkdir] {
        let err = runtime
            .block_on(run_file_op(kind, vec!["C:\\dummy".into()], None, &sta))
            .expect_err("expected validation error when dest is missing");
        assert!(matches!(
            err,
            AppError::InvalidPath(_) | AppError::InvalidName(_)
        ));
    }
}
