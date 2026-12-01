use super::{DirModel, LoadState};
use std::time::{Duration, Instant};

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
    m.set_filter("");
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
