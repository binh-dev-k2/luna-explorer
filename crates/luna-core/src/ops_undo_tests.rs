use super::{apply_inverse, apply_inverse_counted, bin_info_file, plan_batches};
use crate::ops::{perform_tracked, rename_tracked, OpKind, OpOutcome, OpRequest};
use crate::ops_track::Change;
use std::fs;
use std::path::Path;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

fn com() {
    // SAFETY: Each test thread initializes its own STA.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

#[test]
fn maps_recycle_bin_data_file_to_info_file() {
    assert_eq!(
        bin_info_file(r"D:\$Recycle.Bin\S-1-5-21-1\$RABC123.txt").as_deref(),
        Some(r"D:\$Recycle.Bin\S-1-5-21-1\$IABC123.txt")
    );
    assert_eq!(bin_info_file(r"D:\$Recycle.Bin\S-1-5-21-1\other.txt"), None);
    assert_eq!(bin_info_file("no-backslash"), None);
}

#[test]
fn tracked_changes_undo_and_redo() {
    com();
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    fs::create_dir(&sub).unwrap();
    let a = dir.path().join("luna-undo-a.txt");
    fs::write(&a, "a").unwrap();
    let (_, ch) = rename_tracked(&s(&a), "luna-undo-b.txt", None, false).unwrap();
    let b = dir.path().join("luna-undo-b.txt");
    assert_eq!(
        ch,
        vec![Change::Renamed {
            from: s(&a),
            to: s(&b)
        }]
    );
    let redo = apply_inverse(&ch, None, false);
    assert!(redo.error.is_none() && redo.remaining.is_empty() && a.exists() && !b.exists());
    assert!(apply_inverse(&redo.done, None, false).error.is_none() && b.exists());
    let req = OpRequest {
        kind: OpKind::Move,
        sources: vec![s(&b)],
        dest: Some(s(&sub)),
    };
    let (_, ch) = perform_tracked(&req, None, false).unwrap();
    assert!(apply_inverse(&ch, None, false).error.is_none() && b.exists());
    let req = OpRequest {
        kind: OpKind::Recycle,
        sources: vec![s(&b)],
        dest: None,
    };
    let (_, ch) = perform_tracked(&req, None, false).unwrap();
    assert!(!b.exists() && matches!(&ch[..], [Change::Recycled { .. }]));
    if let [Change::Recycled { bin, .. }] = &ch[..] {
        let info = bin_info_file(bin);
        let out = apply_inverse(&ch, None, false);
        assert_eq!(out.outcome, OpOutcome::Done);
        assert!(out.error.is_none() && b.exists());
        if let Some(i) = info {
            assert!(
                !Path::new(&i).exists(),
                "ghost $I info file should be removed: {i}"
            );
        }
    }
    fs::remove_file(&b).ok();
}

#[test]
fn partial_undo_keeps_missing_item_in_remaining() {
    com();
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    fs::create_dir(&sub).unwrap();
    let (f1, f2) = (dir.path().join("f1.txt"), dir.path().join("f2.txt"));
    fs::write(&f1, "1").unwrap();
    fs::write(&f2, "2").unwrap();
    let req = OpRequest {
        kind: OpKind::Move,
        sources: vec![s(&f1), s(&f2)],
        dest: Some(s(&sub)),
    };
    let (_, ch) = perform_tracked(&req, None, false).unwrap();
    fs::remove_file(sub.join("f2.txt")).unwrap();
    let mut ops = 0;
    let out = apply_inverse_counted(&ch, None, false, &mut ops);
    assert_eq!(ops, 1);
    assert!(out.error.is_some() && f1.exists() && out.done.len() == 1 && out.remaining.len() == 1);
}

#[test]
fn undoing_50_moved_files_uses_one_copy_engine_operation() {
    com();
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    fs::create_dir(&sub).unwrap();
    let sources: Vec<String> = (0..50)
        .map(|i| {
            let p = dir.path().join(format!("f_{i:02}.txt"));
            fs::write(&p, b"x").unwrap();
            s(&p)
        })
        .collect();
    let req = OpRequest {
        kind: OpKind::Move,
        sources,
        dest: Some(s(&sub)),
    };
    let (_, ch) = perform_tracked(&req, None, false).unwrap();
    assert_eq!(ch.len(), 50);
    assert_eq!(plan_batches(&ch).len(), 1);
    let mut ops = 0;
    let out = apply_inverse_counted(&ch, None, false, &mut ops);
    assert_eq!(ops, 1, "expected 1 IFileOperation for 50 moved files");
    assert_eq!(out.outcome, OpOutcome::Done);
    assert!(out.error.is_none() && out.remaining.is_empty() && out.done.len() == 50);
    assert!((0..50).all(|i| dir.path().join(format!("f_{i:02}.txt")).exists()));
}

#[test]
fn group_selection_into_folder_and_bulk_rename_undo_redo_and_stale_guard() {
    com();
    let dir = tempfile::tempdir().unwrap();
    let p_a = dir.path().join("a.txt");
    let p_b = dir.path().join("b.txt");
    fs::write(&p_a, b"alpha").unwrap();
    fs::write(&p_b, b"beta").unwrap();

    // 1. Group selection into a new folder, then verify Undo only removes the folder if empty.
    let (fname, (out, ch)) =
        crate::ops::create_folder_with_selection(&s(dir.path()), &[s(&p_a), s(&p_b)], None, false)
            .unwrap();
    assert_eq!(out, OpOutcome::Done);
    let created_dir = dir.path().join(&fname);
    assert!(created_dir.join("a.txt").exists() && created_dir.join("b.txt").exists());
    // Put an extra file inside so Undo moves a.txt & b.txt back but leaves the non-empty folder.
    let extra = created_dir.join("extra.txt");
    fs::write(&extra, b"keep").unwrap();
    let undo_non_empty = apply_inverse(&ch, None, false);
    assert!(undo_non_empty.error.is_none() && p_a.exists() && p_b.exists() && created_dir.exists());
    fs::remove_file(&extra).unwrap();
    // Recreate empty grouping to test clean empty folder removal on Undo.
    let (fname2, (_, ch2)) =
        crate::ops::create_folder_with_selection(&s(dir.path()), &[s(&p_a), s(&p_b)], None, false)
            .unwrap();
    let created_dir2 = dir.path().join(&fname2);
    let undo_empty = apply_inverse(&ch2, None, false);
    assert!(undo_empty.error.is_none() && p_a.exists() && p_b.exists() && !created_dir2.exists());

    // 2. Bulk rename batch undoes & redoes cleanly, and rejects externally modified targets.
    let (_, r1) = rename_tracked(&s(&p_a), "a_v2.txt", None, false).unwrap();
    let (_, r2) = rename_tracked(&s(&p_b), "b_v2.txt", None, false).unwrap();
    let bulk: Vec<Change> = r1.into_iter().chain(r2).collect();
    let stamps = crate::ops::capture_stamps(&bulk);
    // Modify a_v2.txt externally -> undo must refuse without touching b_v2.txt.
    fs::write(dir.path().join("a_v2.txt"), b"alpha modified externally!").unwrap();
    let err = crate::ops::apply_inverse_checked(&bulk, &stamps, None, false).unwrap_err();
    assert_eq!(err, "a_v2.txt");
    assert!(
        dir.path().join("b_v2.txt").exists(),
        "b_v2.txt must remain untouched"
    );

    // Recapture stamps after external edit -> undo + redo both succeed cleanly.
    let stamps2 = crate::ops::capture_stamps(&bulk);
    let (undo_bulk, redo_stamps) =
        crate::ops::apply_inverse_checked(&bulk, &stamps2, None, false).unwrap();
    assert!(undo_bulk.error.is_none() && p_a.exists() && p_b.exists());
    let (redo_bulk, _) =
        crate::ops::apply_inverse_checked(&undo_bulk.done, &redo_stamps, None, false).unwrap();
    assert!(redo_bulk.error.is_none() && dir.path().join("a_v2.txt").exists());
}

#[test]
fn new_file_and_copy_can_undo() {
    com();
    let dir = tempfile::tempdir().unwrap();
    let nf = crate::ops::new_file(&s(dir.path())).unwrap();
    assert_eq!(nf, "New file.txt");
    let ch = vec![Change::Created {
        path: s(&dir.path().join(&nf)),
    }];
    let stamps = crate::ops::capture_stamps(&ch);
    let (out, _) = crate::ops::apply_inverse_checked(&ch, &stamps, None, false).unwrap();
    assert!(out.error.is_none() && !dir.path().join(&nf).exists());
}
