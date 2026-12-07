use super::{DirModel, Event, LoadState, Payload};
use crate::selection::Selection;
use luna_core::sort::SortKey;
use luna_core::FileEntry;
use std::time::{Duration, Instant};

fn entry(name: &str, is_dir: bool) -> FileEntry {
    FileEntry {
        name: name.to_owned(),
        is_dir,
        size: if is_dir { 0 } else { 10 },
        modified: 0,
        created: 0,
        attrs: 0,
    }
}

fn names(m: &DirModel) -> Vec<&str> {
    m.entries.iter().map(|e| e.name.as_str()).collect()
}

fn wait_ready(m: &mut DirModel) {
    let start = Instant::now();
    while m.state == LoadState::Loading {
        m.drain();
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "listing timed out"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn refresh_keeps_entries_and_filter_until_complete() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("apple.txt"), b"x").unwrap();
    std::fs::write(dir.path().join("pear.txt"), b"x").unwrap();
    let mut m = DirModel::new();
    m.open(dir.path().to_string_lossy().into_owned(), || {});
    wait_ready(&mut m);
    m.set_filter("app");
    std::fs::write(dir.path().join("apricot.txt"), b"x").unwrap();
    std::fs::write(dir.path().join("application.txt"), b"x").unwrap();
    m.refresh(|| {});
    assert!(m.is_busy());
    assert_eq!(
        m.entries.len(),
        1,
        "old entries stay visible while refreshing"
    );
    let start = Instant::now();
    while m.is_busy() {
        m.drain();
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "refresh timed out"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let names: Vec<&str> = m.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["apple.txt", "application.txt"], "filter kept");
    assert_eq!(m.total(), 4);
}

#[test]
fn lists_sorts_and_drops_stale_generations() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["b10.txt", "b2.txt", "a.txt"] {
        std::fs::write(dir.path().join(name), b"x").unwrap();
    }
    std::fs::create_dir(dir.path().join("zdir")).unwrap();
    let other = tempfile::tempdir().unwrap();
    let mut m = DirModel::new();
    m.open(other.path().to_string_lossy().into_owned(), || {});
    m.open(dir.path().to_string_lossy().into_owned(), || {});
    wait_ready(&mut m);
    let names: Vec<&str> = m.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["zdir", "a.txt", "b2.txt", "b10.txt"]);
    assert_eq!(m.find_prefix("b", 0), Some(2));
    assert_eq!(m.find_prefix("Z", 3), Some(0));
    m.set_filter("B1");
    assert_eq!(m.entries.len(), 1);
    assert_eq!((m.entries[0].name.as_str(), m.total()), ("b10.txt", 4));
    m.set_filter("re:(unclosed");
    assert!(m.filter_error.is_some());
    assert!(m.entries.is_empty(), "invalid regex clears stale entries");
    m.set_filter("");
    assert!(m.filter_error.is_none());
    assert_eq!(m.entries.len(), 4);
    m.set_sort(luna_core::sort::SortKey::Name);
    assert!(m.descending);
    assert_eq!(m.entries[1].name, "b10.txt");
}

#[test]
fn reports_errors_for_missing_folders() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = DirModel::new();
    m.open(
        dir.path().join("missing").to_string_lossy().into_owned(),
        || {},
    );
    wait_ready(&mut m);
    assert!(matches!(m.state, LoadState::Failed(ref msg) if msg.starts_with("Not found")));
}

#[test]
fn filter_during_loading_and_sort_change_before_complete() {
    let mut m = DirModel::new();
    m.state = LoadState::Loading;
    m.generation = 1;
    // User types a filter before First arrives: First populates `all = Some(...)` cleanly.
    m.set_filter("ap");
    let _ = m.tx.send(Event {
        generation: 1,
        payload: Payload::First {
            entries: vec![
                entry("apple.txt", false),
                entry("banana.txt", false),
                entry("apricot.txt", false),
            ],
            sort: SortKey::Name,
            descending: false,
        },
    });
    assert!(m.drain());
    assert_eq!(m.state, LoadState::Loading);
    assert_eq!(m.total(), 3);
    assert_eq!(names(&m), vec!["apple.txt", "apricot.txt"]);

    // Clearing the filter mid-load restores the full First list (`all` becomes `None`).
    m.set_filter("");
    assert!(m.all.is_none());
    assert_eq!(names(&m), vec!["apple.txt", "banana.txt", "apricot.txt"]);

    // Re-filter and flip sort to descending while Complete was still sorted ascending on worker.
    m.set_filter("a");
    assert!(m.all.is_some());
    m.set_sort(SortKey::Name);
    assert!(m.descending);
    let _ = m.tx.send(Event {
        generation: 1,
        payload: Payload::Complete {
            entries: vec![
                entry("docs", true),
                entry("apple.txt", false),
                entry("apricot.txt", false),
                entry("banana.txt", false),
                entry("plum.txt", false),
            ],
            sort: SortKey::Name,
            descending: false,
        },
    });
    assert!(m.drain());
    assert_eq!(m.state, LoadState::Ready);
    // Complete re-sorts folders-first + descending for files, while keeping active filter `a`.
    assert_eq!(names(&m), vec!["banana.txt", "apricot.txt", "apple.txt"]);
    // Clearing filter restores the full sorted Complete listing including `docs` and `plum.txt`.
    m.set_filter("");
    assert_eq!(m.total(), 5);
    assert_eq!(
        names(&m),
        vec!["docs", "plum.txt", "banana.txt", "apricot.txt", "apple.txt"]
    );
}

#[test]
fn large_folder_keeps_first_batch_and_preserves_selection_across_complete() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..600 {
        std::fs::write(dir.path().join(format!("item_{i:04}.txt")), b"").unwrap();
    }
    let mut m = DirModel::new();
    m.open(dir.path().to_string_lossy().into_owned(), || {});
    let start = Instant::now();
    while m.entries.is_empty() && m.state == LoadState::Loading {
        m.drain();
        assert!(start.elapsed() < Duration::from_secs(5), "First timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
    if m.state == LoadState::Loading {
        // Filtering while First is on screen and unfiltering restores all 512 loaded items.
        let loaded = m.entries.len();
        assert_eq!(loaded, 512);
        m.set_filter("item_000");
        assert!(m.all.is_some() && !m.entries.is_empty() && m.entries.len() < loaded);
        m.set_filter("");
        assert_eq!(m.entries.len(), loaded);
    }
    // Simulate user selecting & focusing an entry before Complete shifts its index.
    let target_name = m.entries[3].name.clone();
    let mut sel = Selection::default();
    sel.reset(m.entries.len());
    sel.click(3);
    let (sel_names, focus_name) = sel.snapshot_names(&m.entries);
    wait_ready(&mut m);
    assert_eq!(m.total(), 600);
    let restored_focus = sel.restore_named(&m.entries, &sel_names, focus_name.as_deref());
    let expected_idx = m
        .entries
        .iter()
        .position(|e| e.name == target_name)
        .expect("target remains in Complete");
    assert_eq!(restored_focus, Some(expected_idx));
    assert_eq!(sel.single(), Some(expected_idx));
}
