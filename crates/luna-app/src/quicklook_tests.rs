use super::{accept_loaded, accept_open};

#[test]
fn discards_stale_background_previews() {
    assert!(accept_loaded(4, false, 4));
    assert!(!accept_loaded(4, false, 3), "stale generation");
    assert!(!accept_loaded(4, true, 4), "native handler took over");
    assert!(accept_open(5, 5));
    assert!(!accept_open(6, 5), "stale open skipped");
}
