use luna_explorer_lib::fs::ops::run_file_op;
use luna_explorer_lib::fs::quick_access::list_quick_access_sync;
use luna_explorer_lib::fs::watch::{
    diff_dir_snapshots, should_full_resync, snapshot_dir_entries, DirWatcher,
};
use luna_explorer_lib::model::{DirChangeEvent, FileOpKind};
use luna_explorer_lib::shell::clipboard::{
    clear_clipboard_sync, read_clipboard_files_sync, write_clipboard_files_sync,
};
use luna_explorer_lib::shell::sta::StaRunner;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tempfile::tempdir;

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("tokio runtime")
}

#[test]
fn file_op_mkdir_copy_and_move_in_temp_dir() {
    let runtime = rt();
    let sta = StaRunner::spawn();
    let dir = tempdir().expect("tempdir");

    // 1. Mkdir
    runtime
        .block_on(run_file_op(
            FileOpKind::Mkdir,
            vec![dir.path().to_string_lossy().to_string()],
            Some("SubFolder".to_owned()),
            &sta,
        ))
        .expect("mkdir");
    let sub = dir.path().join("SubFolder");
    assert!(sub.is_dir());

    // Create sample file
    let src = dir.path().join("hello.txt");
    fs::write(&src, b"hello luna").expect("write source");

    // 2. Copy to SubFolder
    runtime
        .block_on(run_file_op(
            FileOpKind::Copy,
            vec![src.to_string_lossy().to_string()],
            Some(sub.to_string_lossy().to_string()),
            &sta,
        ))
        .expect("copy to sub");
    assert!(src.exists());
    assert!(sub.join("hello.txt").exists());

    // 3. Same-directory Copy (duplicate with FOF_RENAMEONCOLLISION)
    runtime
        .block_on(run_file_op(
            FileOpKind::Copy,
            vec![src.to_string_lossy().to_string()],
            Some(dir.path().to_string_lossy().to_string()),
            &sta,
        ))
        .expect("same-dir copy");
    let count_in_root = fs::read_dir(dir.path())
        .expect("read_dir")
        .filter_map(Result::ok)
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .count();
    assert_eq!(count_in_root, 2, "expected duplicated copy in same folder");

    // 4. Move to another subfolder
    let dest_move = dir.path().join("Moved");
    fs::create_dir(&dest_move).expect("create move target");
    runtime
        .block_on(run_file_op(
            FileOpKind::Move,
            vec![src.to_string_lossy().to_string()],
            Some(dest_move.to_string_lossy().to_string()),
            &sta,
        ))
        .expect("move file");
    assert!(!src.exists());
    assert!(dest_move.join("hello.txt").exists());
}

#[test]
fn quick_access_returns_existing_windows_known_folders() {
    let items = list_quick_access_sync();
    assert!(
        !items.is_empty(),
        "expected at least one Windows Known Folder"
    );
    for item in &items {
        assert!(!item.name.is_empty());
        assert!(
            Path::new(&item.path).is_dir(),
            "known folder does not exist: {}",
            item.path
        );
    }
}

#[test]
fn clipboard_roundtrip_writes_and_reads_cf_hdrop_and_effect() {
    let dir = tempdir().expect("tempdir");
    let p1 = dir.path().join("alpha.txt").to_string_lossy().to_string();
    let p2 = dir.path().join("beta.bin").to_string_lossy().to_string();

    write_clipboard_files_sync(&[p1.clone(), p2.clone()], false).expect("copy to clipboard");
    let (read_copy, is_cut_copy) = read_clipboard_files_sync().expect("read copy clipboard");
    assert_eq!(read_copy, vec![p1.clone(), p2.clone()]);
    assert!(!is_cut_copy);

    write_clipboard_files_sync(std::slice::from_ref(&p1), true).expect("cut to clipboard");
    let (read_cut, is_cut_flag) = read_clipboard_files_sync().expect("read cut clipboard");
    assert_eq!(read_cut, vec![p1]);
    assert!(is_cut_flag);

    clear_clipboard_sync().expect("clear clipboard");
    let (empty, _) = read_clipboard_files_sync().expect("read cleared clipboard");
    assert!(empty.is_empty());
}

#[test]
fn dir_watcher_emits_debounced_added_modified_and_removed_diffs() {
    let dir = tempdir().expect("tempdir");
    let dir_str = dir.path().to_string_lossy().to_string();
    let watcher = DirWatcher::default();
    let (tx, rx) = mpsc::channel::<DirChangeEvent>();

    watcher
        .watch_with_callback(dir_str.clone(), move |ev| {
            let _ = tx.send(ev);
        })
        .expect("start watch");

    let file_path = dir.path().join("watched.txt");
    {
        let mut f = File::create(&file_path).expect("create file");
        f.write_all(b"initial bytes").expect("write initial");
        f.sync_all().ok();
    }

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut saw_added = false;
    while Instant::now() < deadline && !saw_added {
        if let Ok(ev) = rx.recv_timeout(Duration::from_millis(300)) {
            if ev.added.iter().any(|e| e.name == "watched.txt") {
                saw_added = true;
            }
        }
    }
    assert!(saw_added, "expected added event for watched.txt");

    fs::write(&file_path, b"modified contents longer").expect("modify file");
    let deadline_mod = Instant::now() + Duration::from_secs(3);
    let mut saw_mod = false;
    while Instant::now() < deadline_mod && !saw_mod {
        if let Ok(ev) = rx.recv_timeout(Duration::from_millis(300)) {
            if ev.modified.iter().any(|e| e.name == "watched.txt") {
                saw_mod = true;
            }
        }
    }
    assert!(saw_mod, "expected modified event for watched.txt");

    fs::remove_file(&file_path).expect("remove file");
    let deadline_rm = Instant::now() + Duration::from_secs(3);
    let mut saw_removed = false;
    while Instant::now() < deadline_rm && !saw_removed {
        if let Ok(ev) = rx.recv_timeout(Duration::from_millis(300)) {
            if ev.removed.iter().any(|n| n == "watched.txt") {
                saw_removed = true;
            }
        }
    }
    assert!(saw_removed, "expected removed event for watched.txt");

    watcher.unwatch(Some(&dir_str));
}

#[test]
fn watch_overflow_detection_and_full_resync_diff_in_temp_dir() {
    // 0 bytes transferred on success or ERROR_NOTIFY_ENUM_DIR (1022) must trigger full resync.
    assert!(should_full_resync(true, 0, 0));
    assert!(should_full_resync(false, 1022, 0));
    assert!(!should_full_resync(true, 0, 64));
    assert!(!should_full_resync(false, 5, 0));

    let dir = tempdir().expect("tempdir");
    let dir_str = dir.path().to_string_lossy().to_string();
    fs::write(dir.path().join("keep.txt"), b"v1").expect("write keep");
    fs::write(dir.path().join("old.txt"), b"delete me").expect("write old");

    let before = snapshot_dir_entries(&dir_str).expect("initial snapshot");
    fs::write(dir.path().join("keep.txt"), b"v2 longer content").expect("modify keep");
    fs::remove_file(dir.path().join("old.txt")).expect("remove old");
    fs::write(dir.path().join("new.txt"), b"brand new").expect("create new");
    let after = snapshot_dir_entries(&dir_str).expect("resync snapshot");

    let diff = diff_dir_snapshots(&before, &after, &dir_str).expect("expected resync diff");
    assert_eq!(diff.added.len(), 1);
    assert_eq!(diff.added[0].name, "new.txt");
    assert_eq!(diff.modified.len(), 1);
    assert_eq!(diff.modified[0].name, "keep.txt");
    assert_eq!(diff.removed, vec!["old.txt".to_owned()]);
    assert!(diff_dir_snapshots(&after, &after, &dir_str).is_none());
}
