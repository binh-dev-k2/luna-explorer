use super::{Job, UndoStack};
use crate::i18n::{set_lang, Lang};
use luna_core::ops::{self, OpKind, OpOutcome, OpRequest, UndoOutcome};
use luna_core::ops_track::Change;
use std::fs;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

#[test]
fn partial_undo_keeps_one_entry_in_history() {
    // SAFETY: Test thread initializes its own STA for copy-engine calls.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    fs::create_dir(&sub).unwrap();
    let f1 = dir.path().join("one.txt");
    let f2 = dir.path().join("two.txt");
    fs::write(&f1, "1").unwrap();
    fs::write(&f2, "2").unwrap();
    let s = |p: &std::path::Path| p.to_string_lossy().into_owned();
    let req = OpRequest {
        kind: OpKind::Move,
        sources: vec![s(&f1), s(&f2)],
        dest: Some(s(&sub)),
    };
    let (_, changes) = ops::perform_tracked(&req, None, false).unwrap();
    let mut stack = UndoStack::default();
    stack.record(changes);
    fs::remove_file(sub.join("two.txt")).unwrap();
    let pending = stack.undo.pop().unwrap();
    let out = ops::apply_inverse(&pending.changes, None, false);
    let msg = stack.apply_outcome(Job::Undo, pending.label, out);
    assert!(msg.is_some());
    assert_eq!(stack.undo.len(), 1);
    assert_eq!(stack.undo[0].changes.len(), 1, "missing file stays in Undo");
    assert_eq!(stack.redo.len(), 1);
    assert_eq!(
        stack.redo[0].changes.len(),
        1,
        "restored file moves to Redo"
    );
    assert!(f1.exists());
}

#[test]
fn undo_and_redo_messages_keep_original_operation_name() {
    set_lang(Lang::Vietnamese);
    let mut stack = UndoStack::default();

    stack.record(vec![Change::Recycled {
        from: r"D:\tmp\a.txt".into(),
        bin: r"D:\$RECYCLE.BIN\S-1\$R1.txt".into(),
    }]);
    let e = stack.undo.pop().unwrap();
    assert_eq!(
        stack.apply_outcome(
            Job::Undo,
            e.label,
            UndoOutcome {
                outcome: OpOutcome::Done,
                done: vec![Change::Copied {
                    to: r"D:\tmp\a.txt".into(),
                }],
                remaining: Vec::new(),
                error: None,
            },
        ),
        Some("Đã hoàn tác: xoá".to_owned())
    );
    let r = stack.redo.pop().unwrap();
    assert_eq!(
        stack.apply_outcome(
            Job::Redo,
            r.label,
            UndoOutcome {
                outcome: OpOutcome::Done,
                done: vec![Change::Recycled {
                    from: r"D:\tmp\a.txt".into(),
                    bin: r"D:\$RECYCLE.BIN\S-1\$R2.txt".into(),
                }],
                remaining: Vec::new(),
                error: None,
            },
        ),
        Some("Đã làm lại: xoá".to_owned())
    );

    for (label, undo_vi, redo_vi) in [
        (
            "new folder",
            "Đã hoàn tác: tạo thư mục",
            "Đã làm lại: tạo thư mục",
        ),
        ("new file", "Đã hoàn tác: tạo tệp", "Đã làm lại: tạo tệp"),
        (
            "new folder with selection",
            "Đã hoàn tác: gom vào thư mục",
            "Đã làm lại: gom vào thư mục",
        ),
        ("compress", "Đã hoàn tác: nén ZIP", "Đã làm lại: nén ZIP"),
        ("extract", "Đã hoàn tác: giải nén", "Đã làm lại: giải nén"),
    ] {
        stack.record_labeled(
            label,
            vec![Change::Created {
                path: r"D:\tmp\item".into(),
            }],
        );
        let e = stack.undo.pop().unwrap();
        assert_eq!(
            stack.apply_outcome(
                Job::Undo,
                e.label,
                UndoOutcome {
                    outcome: OpOutcome::Done,
                    done: vec![Change::Recycled {
                        from: r"D:\tmp\item".into(),
                        bin: r"D:\$RECYCLE.BIN\S-1\$R3".into(),
                    }],
                    remaining: Vec::new(),
                    error: None,
                },
            ),
            Some(undo_vi.to_owned())
        );
        let r = stack.redo.pop().unwrap();
        assert_eq!(
            stack.apply_outcome(
                Job::Redo,
                r.label,
                UndoOutcome {
                    outcome: OpOutcome::Done,
                    done: vec![Change::Copied {
                        to: r"D:\tmp\item".into(),
                    }],
                    remaining: Vec::new(),
                    error: None,
                },
            ),
            Some(redo_vi.to_owned())
        );
    }

    set_lang(Lang::English);
    let e_mv = stack.apply_outcome(
        Job::Undo,
        "move",
        UndoOutcome {
            outcome: OpOutcome::Done,
            done: vec![
                Change::Moved {
                    from: r"D:\b\1".into(),
                    to: r"D:\a\1".into(),
                },
                Change::Moved {
                    from: r"D:\b\2".into(),
                    to: r"D:\a\2".into(),
                },
            ],
            remaining: Vec::new(),
            error: None,
        },
    );
    assert_eq!(e_mv, Some("Undid move (2 items)".to_owned()));
}
