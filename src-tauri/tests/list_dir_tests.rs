use luna_explorer_lib::error::AppError;
use luna_explorer_lib::fs::list::{normalize_extended_path, stream_dir_sync, BATCH_SIZE};
use luna_explorer_lib::model::{CancelToken, DirBatch, FileEntry};
use std::fs::{self, File};
use std::io::Write;
use std::process::Command;
use tempfile::tempdir;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
};

fn collect_all(path: &str, batch_size: usize) -> Result<Vec<DirBatch>, AppError> {
    let token = CancelToken::new();
    let mut batches = Vec::new();
    stream_dir_sync(path, 42, batch_size, &token, |batch| {
        batches.push(batch);
        Ok(())
    })?;
    Ok(batches)
}

fn flatten(batches: Vec<DirBatch>) -> Vec<FileEntry> {
    batches.into_iter().flat_map(|b| b.entries).collect()
}

#[test]
fn lists_files_and_subdirectories_with_exact_metadata() {
    let root = tempdir().expect("tempdir");
    fs::create_dir(root.path().join("SubFolder")).expect("mkdir");
    let mut f = File::create(root.path().join("readme.MD")).expect("create file");
    f.write_all(b"hello luna").expect("write bytes");
    drop(f);

    let batches = collect_all(&root.path().to_string_lossy(), BATCH_SIZE).expect("list");
    assert_eq!(batches.len(), 1);
    assert!(batches[0].done);
    assert_eq!(batches[0].request_id, 42);

    let entries = flatten(batches);
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|e| e.name != "." && e.name != ".."));

    let dir_entry = entries.iter().find(|e| e.name == "SubFolder").expect("dir");
    assert!(dir_entry.is_dir);
    assert_eq!(dir_entry.size, 0);
    assert_eq!(dir_entry.ext, "");

    let file_entry = entries
        .iter()
        .find(|e| e.name == "readme.MD")
        .expect("file");
    assert!(!file_entry.is_dir);
    assert_eq!(file_entry.size, 10);
    assert_eq!(file_entry.ext, "md");
    assert!(file_entry.modified > 0);
    assert!(file_entry.created > 0);
}

#[test]
fn preserves_hidden_file_attribute() {
    let root = tempdir().expect("tempdir");
    let hidden_path = root.path().join("secret.ini");
    File::create(&hidden_path).expect("create hidden file");

    let extended = normalize_extended_path(&hidden_path.to_string_lossy()).expect("norm");
    let wide: Vec<u16> = extended.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 path pointing to an existing temp file.
    unsafe {
        SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_ATTRIBUTE_HIDDEN)
            .expect("set hidden attribute");
    }

    let entries = flatten(collect_all(&root.path().to_string_lossy(), BATCH_SIZE).expect("list"));
    let entry = entries
        .iter()
        .find(|e| e.name == "secret.ini")
        .expect("hidden entry");
    assert_ne!(entry.attrs & FILE_ATTRIBUTE_HIDDEN.0, 0);
}

#[test]
fn handles_vietnamese_unicode_names() {
    let root = tempdir().expect("tempdir");
    let dir_name = "Thư mục Tiếng Việt";
    let file_name = "Báo cáo tài chính 2026.XLSX";
    fs::create_dir(root.path().join(dir_name)).expect("create unicode dir");
    File::create(root.path().join(file_name)).expect("create unicode file");

    let entries = flatten(collect_all(&root.path().to_string_lossy(), BATCH_SIZE).expect("list"));
    assert!(entries.iter().any(|e| e.name == dir_name && e.is_dir));
    assert!(entries
        .iter()
        .any(|e| e.name == file_name && !e.is_dir && e.ext == "xlsx"));
}

#[test]
fn handles_paths_exceeding_260_characters() {
    let root = tempdir().expect("tempdir");
    let seg = "long_segment_1234567890_abcdefghijklmnopqrstuvwxyz";
    let mut deep = root.path().to_path_buf();
    for _ in 0..6 {
        deep.push(seg);
    }
    let deep_str = deep.to_string_lossy().to_string();
    assert!(deep_str.len() > 260, "expected path > 260 chars");

    let extended_dir = normalize_extended_path(&deep_str).expect("norm");
    fs::create_dir_all(&extended_dir).expect("create deep dirs");
    File::create(format!("{extended_dir}\\long_target.txt")).expect("create deep file");

    let entries = flatten(collect_all(&deep_str, BATCH_SIZE).expect("list deep dir"));
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "long_target.txt");
}

#[test]
fn handles_directory_junction_without_error() {
    let root = tempdir().expect("tempdir");
    let target = root.path().join("target_dir");
    let junction = root.path().join("link_dir");
    fs::create_dir(&target).expect("create target");

    let status = Command::new("cmd")
        .args([
            "/C",
            "mklink",
            "/J",
            &junction.to_string_lossy(),
            &target.to_string_lossy(),
        ])
        .status()
        .expect("run mklink /J");
    assert!(status.success(), "mklink /J failed");

    let entries = flatten(collect_all(&root.path().to_string_lossy(), BATCH_SIZE).expect("list"));
    let link = entries
        .iter()
        .find(|e| e.name == "link_dir")
        .expect("junction entry");
    assert!(link.is_dir);
    assert_ne!(link.attrs & FILE_ATTRIBUTE_REPARSE_POINT.0, 0);
}

#[test]
fn streams_in_batches_of_2000_entries() {
    let root = tempdir().expect("tempdir");
    let base = normalize_extended_path(&root.path().to_string_lossy()).expect("norm");
    for idx in 0..2050 {
        File::create(format!("{base}\\f_{idx:04}.txt")).expect("create file");
    }

    let batches = collect_all(&root.path().to_string_lossy(), BATCH_SIZE).expect("list");
    assert_eq!(batches.len(), 2);
    assert_eq!(batches[0].entries.len(), 2000);
    assert!(!batches[0].done);
    assert_eq!(batches[1].entries.len(), 50);
    assert!(batches[1].done);
}

#[test]
fn cancels_mid_stream_when_token_triggered() {
    let root = tempdir().expect("tempdir");
    for idx in 0..25 {
        File::create(root.path().join(format!("item_{idx:02}.txt"))).expect("create file");
    }

    let token = CancelToken::new();
    let mut batches = Vec::new();
    let res = stream_dir_sync(&root.path().to_string_lossy(), 7, 10, &token, |batch| {
        batches.push(batch);
        token.cancel();
        Ok(())
    });
    assert!(res.is_ok());
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].entries.len(), 10);
    assert!(!batches[0].done);
}

#[test]
fn handles_empty_directory_gracefully() {
    let root = tempdir().expect("tempdir");
    let batches = collect_all(&root.path().to_string_lossy(), BATCH_SIZE).expect("list empty");
    assert_eq!(batches.len(), 1);
    assert!(batches[0].entries.is_empty());
    assert!(batches[0].done);
}

#[test]
fn returns_not_found_for_missing_directory() {
    let root = tempdir().expect("tempdir");
    let missing = root.path().join("does_not_exist");
    let err = collect_all(&missing.to_string_lossy(), BATCH_SIZE).expect_err("expected error");
    assert!(matches!(err, AppError::NotFound(_)));
}

#[test]
fn returns_not_a_directory_for_file_path() {
    let root = tempdir().expect("tempdir");
    let file_path = root.path().join("plain.txt");
    File::create(&file_path).expect("create file");
    let err = collect_all(&file_path.to_string_lossy(), BATCH_SIZE).expect_err("expected error");
    assert!(matches!(err, AppError::NotADirectory(_)));
}
