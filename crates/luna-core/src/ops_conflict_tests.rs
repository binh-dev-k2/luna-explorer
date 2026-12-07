use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

fn com() {
    // SAFETY: Each test thread initializes its own STA.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

#[test]
fn numbers_collision_names_preserving_extensions() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(numbered_name("a.txt", 2), "a (2).txt");
    assert_eq!(numbered_name("archive.tar.gz", 3), "archive.tar (3).gz");
    assert_eq!(numbered_name("README", 2), "README (2)");
    assert_eq!(numbered_name(".gitignore", 2), ".gitignore (2)");

    std::fs::write(dir.path().join("a.txt"), b"1").unwrap();
    std::fs::write(dir.path().join("a (2).txt"), b"2").unwrap();
    assert_eq!(number_collision_name(dir.path(), "a.txt"), "a (3).txt");
}

#[test]
fn merges_folders_and_resolves_keep_both_skip_and_replace() {
    com();
    let root = tempfile::tempdir().unwrap();
    let src_sub = root.path().join("src").join("docs");
    let dst_sub = root.path().join("dst").join("docs");
    std::fs::create_dir_all(&src_sub).unwrap();
    std::fs::create_dir_all(&dst_sub).unwrap();

    std::fs::write(src_sub.join("a.txt"), b"new_a").unwrap();
    std::fs::write(src_sub.join("b.txt"), b"new_b").unwrap();
    std::fs::write(src_sub.join("c.txt"), b"new_c").unwrap();
    std::fs::write(dst_sub.join("a.txt"), b"old_a").unwrap();
    std::fs::write(dst_sub.join("b.txt"), b"old_b").unwrap();

    let req = OpRequest {
        kind: OpKind::Copy,
        sources: vec![s(&src_sub)],
        dest: Some(s(&root.path().join("dst"))),
    };
    let (outcome, changes) =
        perform_with_conflicts(&req, None, true, |info| match info.name.as_str() {
            "a.txt" => (ConflictChoice::KeepBoth, false),
            "b.txt" => (ConflictChoice::Skip, false),
            _ => (ConflictChoice::Skip, false),
        })
        .unwrap();
    assert_eq!(outcome, OpOutcome::Done);
    assert_eq!(std::fs::read(dst_sub.join("a.txt")).unwrap(), b"old_a");
    assert_eq!(std::fs::read(dst_sub.join("a (2).txt")).unwrap(), b"new_a");
    assert_eq!(std::fs::read(dst_sub.join("b.txt")).unwrap(), b"old_b");
    assert_eq!(std::fs::read(dst_sub.join("c.txt")).unwrap(), b"new_c");
    assert!(!changes.is_empty());

    // Verify Replace moves old file to Recycle Bin and restores cleanly on Undo.
    let src2 = root.path().join("src").join("rep.txt");
    let dst_dir = root.path().join("dst");
    let dst2 = dst_dir.join("rep.txt");
    std::fs::write(&src2, b"fresh").unwrap();
    std::fs::write(&dst2, b"old_content").unwrap();
    let rep_req = OpRequest {
        kind: OpKind::Copy,
        sources: vec![s(&src2)],
        dest: Some(s(&dst_dir)),
    };
    let (_, rep_changes) =
        perform_with_conflicts(&rep_req, None, true, |_| (ConflictChoice::Replace, true)).unwrap();
    assert_eq!(std::fs::read(&dst2).unwrap(), b"fresh");
    assert!(rep_changes
        .iter()
        .any(|c| matches!(c, Change::Recycled { .. })));
    let undo_out = crate::ops::apply_inverse(&rep_changes, None, false);
    assert!(undo_out.error.is_none());
    assert_eq!(std::fs::read(&dst2).unwrap(), b"old_content");
}

#[test]
fn paste_into_same_folder_duplicates_silently_without_dialog() {
    com();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.txt");
    let folder = dir.path().join("pack");
    std::fs::write(&file, b"hello").unwrap();
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("in.txt"), b"x").unwrap();

    let prompts = AtomicUsize::new(0);
    let req = OpRequest {
        kind: OpKind::Copy,
        sources: vec![s(&file), s(&folder)],
        dest: Some(s(dir.path())),
    };
    let (outcome, _) = perform_with_conflicts(&req, None, true, |_| {
        prompts.fetch_add(1, Ordering::Relaxed);
        (ConflictChoice::Cancel, false)
    })
    .unwrap();
    assert_eq!(outcome, OpOutcome::Done);
    assert_eq!(prompts.load(Ordering::Relaxed), 0);
    assert_eq!(
        std::fs::read(dir.path().join("note (2).txt")).unwrap(),
        b"hello"
    );
    assert!(dir.path().join("pack (2)").join("in.txt").exists());
}

#[test]
fn recycle_failure_prompts_before_any_permanent_delete() {
    com();
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("src.txt");
    let dst_dir = root.path().join("dst");
    std::fs::create_dir(&dst_dir).unwrap();
    let dst = dst_dir.join("src.txt");
    std::fs::write(&src, b"new").unwrap();
    std::fs::write(&dst, b"precious").unwrap();

    let req = OpRequest {
        kind: OpKind::Copy,
        sources: vec![s(&src)],
        dest: Some(s(&dst_dir)),
    };
    let delete_calls = AtomicUsize::new(0);
    let (outcome, _) = perform_with_conflicts_impl(
        &req,
        None,
        true,
        |info| {
            if info.no_recycle_bin {
                (ConflictChoice::Skip, false)
            } else {
                (ConflictChoice::Replace, false)
            }
        },
        |p, _| Err(CoreError::InvalidPath(format!("no bin on {p}"))),
        |_, _| {
            delete_calls.fetch_add(1, Ordering::Relaxed);
            Ok(Vec::new())
        },
    )
    .unwrap();
    assert_eq!(outcome, OpOutcome::Done);
    assert_eq!(
        delete_calls.load(Ordering::Relaxed),
        0,
        "must never delete without confirmation"
    );
    assert_eq!(std::fs::read(&dst).unwrap(), b"precious");

    // Once user explicitly chooses ReplacePermanent, permanent deletion proceeds.
    let (outcome2, _) = perform_with_conflicts_impl(
        &req,
        None,
        true,
        |info| {
            if info.no_recycle_bin {
                (ConflictChoice::ReplacePermanent, false)
            } else {
                (ConflictChoice::Replace, false)
            }
        },
        |p, _| Err(CoreError::InvalidPath(format!("no bin on {p}"))),
        |p, owner| {
            delete_calls.fetch_add(1, Ordering::Relaxed);
            delete_permanently(p, owner)
        },
    )
    .unwrap();
    assert_eq!(outcome2, OpOutcome::Done);
    assert_eq!(delete_calls.load(Ordering::Relaxed), 1);
    assert_eq!(std::fs::read(&dst).unwrap(), b"new");
}
