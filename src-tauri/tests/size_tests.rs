use luna_explorer_lib::error::AppError;
use luna_explorer_lib::fs::list::normalize_extended_path;
use luna_explorer_lib::fs::size::{align_to_cluster, scan_dir_sizes_sync, volume_cluster_size};
use luna_explorer_lib::model::{CancelToken, DirSizeBatch, DirSizeItem};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

fn write_bytes(path: &Path, len: usize) {
    let mut f = File::create(path).expect("create test file");
    if len > 0 {
        f.write_all(&vec![b'x'; len]).expect("write test bytes");
    }
}

fn collect_size_batches(path: &str, request_id: u64) -> Result<Vec<DirSizeBatch>, AppError> {
    let token = CancelToken::new();
    let mut batches = Vec::new();
    scan_dir_sizes_sync(path, request_id, &token, |batch| {
        batches.push(batch);
        Ok(())
    })?;
    Ok(batches)
}

fn final_items_map(batches: &[DirSizeBatch]) -> HashMap<String, DirSizeItem> {
    let mut map = HashMap::new();
    for batch in batches {
        for item in &batch.items {
            map.insert(item.name.clone(), item.clone());
        }
    }
    map
}

fn create_junction(link: &Path, target: &Path) {
    let status = Command::new("cmd")
        .args([
            "/C",
            "mklink",
            "/J",
            &link.to_string_lossy(),
            &target.to_string_lossy(),
        ])
        .status()
        .expect("run mklink /J");
    assert!(status.success(), "mklink /J failed");
}

#[test]
fn aligns_file_sizes_to_cluster_boundaries() {
    assert_eq!(align_to_cluster(0, 4096, 0), 0);
    assert_eq!(align_to_cluster(1, 4096, 0), 4096);
    assert_eq!(align_to_cluster(4096, 4096, 0), 4096);
    assert_eq!(align_to_cluster(4097, 4096, 0), 8192);
    assert_eq!(align_to_cluster(1, 128, 0), 512);
    assert_eq!(align_to_cluster(10_000, 4096, 0x0040_0000), 0);
}

#[test]
fn volume_cluster_size_returns_valid_power_of_two() {
    let root = tempdir().expect("tempdir");
    let raw = root.path().to_string_lossy().to_string();
    let cluster = volume_cluster_size(&raw);
    assert!(cluster >= 512);
    assert!(cluster.is_power_of_two());

    let extended = normalize_extended_path(&raw).expect("normalize");
    assert_eq!(volume_cluster_size(&extended), cluster);
}

fn assert_vietnamese_items(batches: &[DirSizeBatch], cluster: u64) {
    let items = final_items_map(batches);
    let file_item = items.get("Tài liệu 2026.txt").expect("immediate file");
    assert_eq!(
        file_item,
        &DirSizeItem {
            name: "Tài liệu 2026.txt".into(),
            size: 10,
            allocated: align_to_cluster(10, cluster, 0),
            files: 1,
            folders: 0,
            scanning: false,
        }
    );

    let sub_item = items.get("Thư mục Tiếng Việt").expect("unicode subdir");
    assert_eq!(sub_item.size, 5000 + 4096);
    assert_eq!(
        sub_item.allocated,
        align_to_cluster(5000, cluster, 0) + align_to_cluster(4096, cluster, 0)
    );
    assert_eq!(sub_item.files, 3);
    assert_eq!(sub_item.folders, 1);
    assert!(!sub_item.scanning);

    let empty_item = items.get("Trống").expect("empty subdir");
    assert_eq!(empty_item.size, 0);
    assert_eq!(empty_item.files, 0);
    assert_eq!(empty_item.folders, 0);
    assert!(!empty_item.scanning);
}

#[test]
fn scans_nested_vietnamese_tree_with_exact_totals() {
    let root = tempdir().expect("tempdir");
    let cluster = volume_cluster_size(&root.path().to_string_lossy());
    write_bytes(&root.path().join("Tài liệu 2026.txt"), 10);

    let sub = root.path().join("Thư mục Tiếng Việt");
    let nested = sub.join("Lưu trữ");
    fs::create_dir_all(&nested).expect("mkdir nested");
    fs::create_dir(root.path().join("Trống")).expect("mkdir empty");
    write_bytes(&sub.join("Báo cáo.csv"), 5000);
    write_bytes(&nested.join("Ảnh kỷ yếu.png"), 0);
    write_bytes(&nested.join("Ghi chú.md"), 4096);

    let batches = collect_size_batches(&root.path().to_string_lossy(), 99).expect("scan");
    assert!(batches.len() >= 2);
    assert!(!batches[0].done);
    assert!(batches.iter().all(|b| b.request_id == 99));

    let last = batches.last().expect("last batch");
    assert!(last.done);
    assert!(last.items.is_empty());

    let expected_alloc = align_to_cluster(10, cluster, 0)
        + align_to_cluster(5000, cluster, 0)
        + align_to_cluster(4096, cluster, 0);
    assert_eq!(last.total_size, 10 + 5000 + 4096);
    assert_eq!(last.total_allocated, expected_alloc);
    assert_eq!(last.total_files, 4);
    assert_eq!(last.total_folders, 3);
    assert_vietnamese_items(&batches, cluster);
}

#[test]
fn skips_reparse_point_recursion_for_junctions() {
    let outer = tempdir().expect("tempdir");
    let sibling = outer.path().join("sibling_target");
    let scan_root = outer.path().join("scan_root");
    let nested_holder = scan_root.join("nested_holder");
    fs::create_dir_all(&sibling).expect("mkdir sibling");
    fs::create_dir_all(&nested_holder).expect("mkdir holder");
    write_bytes(&sibling.join("ten_kb.bin"), 10_240);

    create_junction(&scan_root.join("top_junction"), &sibling);
    create_junction(&nested_holder.join("inner_junction"), &sibling);

    let batches = collect_size_batches(&scan_root.to_string_lossy(), 17).expect("scan");
    let last = batches.last().expect("last batch");
    assert!(last.done);
    assert_eq!(last.total_size, 0);
    assert_eq!(last.total_allocated, 0);
    assert_eq!(last.total_files, 0);
    assert_eq!(last.total_folders, 3);

    let items = final_items_map(&batches);
    let top_junc = items.get("top_junction").expect("top junction");
    assert_eq!(top_junc.size, 0);
    assert_eq!(top_junc.files, 0);
    assert!(!top_junc.scanning);

    let holder = items.get("nested_holder").expect("holder");
    assert_eq!(holder.size, 0);
    assert_eq!(holder.files, 0);
    assert_eq!(holder.folders, 1);
    assert!(!holder.scanning);
}

#[test]
fn cancels_scan_early_without_emitting_done() {
    let root = tempdir().expect("tempdir");
    for idx in 0..8 {
        let sub = root.path().join(format!("dir_{idx:02}"));
        fs::create_dir(&sub).expect("mkdir");
        write_bytes(&sub.join("data.bin"), 512);
    }

    let token = CancelToken::new();
    let mut batches = Vec::new();
    let res = scan_dir_sizes_sync(&root.path().to_string_lossy(), 55, &token, |batch| {
        batches.push(batch);
        token.cancel();
        Ok(())
    });
    assert!(res.is_ok());
    assert_eq!(batches.len(), 1);
    assert!(!batches[0].done);
}

#[test]
fn handles_empty_missing_and_file_paths() {
    let root = tempdir().expect("tempdir");
    let empty_batches = collect_size_batches(&root.path().to_string_lossy(), 3).expect("empty");
    assert_eq!(empty_batches.len(), 1);
    assert!(empty_batches[0].items.is_empty());
    assert!(empty_batches[0].done);
    assert_eq!(empty_batches[0].total_size, 0);

    let missing = root.path().join("no_such_dir");
    let missing_err = collect_size_batches(&missing.to_string_lossy(), 4).expect_err("missing");
    assert!(matches!(missing_err, AppError::NotFound(_)));

    let file_path = root.path().join("plain.txt");
    write_bytes(&file_path, 4);
    let file_err = collect_size_batches(&file_path.to_string_lossy(), 5).expect_err("not dir");
    assert!(matches!(file_err, AppError::NotADirectory(_)));
}
