use super::*;
use luna_core::task_ops::TaskKind;
use std::time::Instant;

fn sample(id: u64, state: TaskState, expanded: bool) -> TaskRecord {
    TaskRecord {
        id,
        kind: TaskKind::Copy,
        title: "Copy: Batch_4K".into(),
        from_path: r"D:\src".into(),
        to_path: r"D:\dst".into(),
        bytes_done: 50,
        bytes_total: 100,
        items_done: 1,
        items_total: 2,
        state,
        expanded,
        started_at: Instant::now(),
        elapsed_ms: 120,
        avg_speed_bps: 2048,
    }
}

#[test]
fn tasks_view_hit_tests_header_and_card_actions() {
    let list = vec![
        sample(1, TaskState::Running, false),
        sample(2, TaskState::Completed, true),
    ];
    let (w, h) = popup_size(&list, 1.0);
    assert!(h > HEADER_H_DIP + COLLAPSED_CARD_DIP);
    assert_eq!(
        hit_test(&list, 100.0, 200.0, 0.0, 100.0 + w - 20.0, 210.0, 1.0),
        Some(TaskHit::Collapse)
    );
    assert_eq!(
        hit_test(&list, 100.0, 200.0, 0.0, 100.0 + w - 80.0, 210.0, 1.0),
        Some(TaskHit::ClearAll)
    );
    let card1_top = 200.0 + HEADER_H_DIP + 2.0;
    assert_eq!(
        hit_test(
            &list,
            100.0,
            200.0,
            0.0,
            100.0 + w - 50.0,
            card1_top + 12.0,
            1.0
        ),
        Some(TaskHit::PauseResume(1))
    );
    assert_eq!(
        hit_test(
            &list,
            100.0,
            200.0,
            0.0,
            100.0 + w - 24.0,
            card1_top + 12.0,
            1.0
        ),
        Some(TaskHit::Cancel(1))
    );
    assert_eq!(
        hit_test(&list, 100.0, 200.0, 0.0, 150.0, card1_top + 12.0, 1.0),
        Some(TaskHit::ToggleExpand(1))
    );
    let failed = sample(3, TaskState::Failed("Password required".into()), true);
    assert!(card_height(&failed, 1.0) > card_height(&list[1], 1.0));
}
