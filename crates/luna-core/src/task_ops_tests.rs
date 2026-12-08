use super::*;

#[test]
fn task_store_state_pause_cancel_and_clear() {
    let mut store = TaskStore::default();
    let id = store.alloc_id();
    let ctrl = TaskControl::new();
    store.register(
        TaskRecord {
            id,
            kind: TaskKind::Copy,
            title: "Copy: Batch".into(),
            from_path: r"D:\a".into(),
            to_path: r"D:\b".into(),
            bytes_done: 0,
            bytes_total: 1000,
            items_done: 0,
            items_total: 5,
            state: TaskState::Running,
            expanded: false,
            started_at: Instant::now(),
            elapsed_ms: 0,
            avg_speed_bps: 0,
        },
        Arc::clone(&ctrl),
    );
    assert_eq!(store.active_count(), 1);
    store.toggle_pause(id);
    assert!(ctrl.is_paused());
    assert_eq!(store.tasks[0].state, TaskState::Paused);
    store.toggle_pause(id);
    assert!(!ctrl.is_paused());
    assert_eq!(store.tasks[0].state, TaskState::Running);

    store.apply(TaskUpdate::Progress {
        id,
        bytes_done: 500,
        bytes_total: 1000,
        items_done: 2,
        items_total: 5,
    });
    assert!((store.tasks[0].fraction() - 0.5).abs() < 0.01);

    let id2 = store.alloc_id();
    store.register(
        TaskRecord {
            id: id2,
            kind: TaskKind::Compress,
            title: "Compress: Zip".into(),
            from_path: String::new(),
            to_path: String::new(),
            bytes_done: 100,
            bytes_total: 100,
            items_done: 1,
            items_total: 1,
            state: TaskState::Completed,
            expanded: false,
            started_at: Instant::now(),
            elapsed_ms: 120,
            avg_speed_bps: 0,
        },
        TaskControl::new(),
    );
    store.clear_finished();
    assert_eq!(store.tasks.len(), 1);
    assert_eq!(store.tasks[0].id, id);

    store.cancel(id);
    assert!(ctrl.is_cancelled());
    assert!(!ctrl.checkpoint());
    assert_eq!(store.active_count(), 0);
}

#[test]
fn pause_checkpoint_wakes_on_resume() {
    let ctrl = TaskControl::new();
    ctrl.set_paused(true);
    let c2 = Arc::clone(&ctrl);
    let h = std::thread::spawn(move || c2.checkpoint());
    std::thread::sleep(Duration::from_millis(20));
    ctrl.set_paused(false);
    assert!(h.join().unwrap());
}
