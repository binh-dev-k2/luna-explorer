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
