use std::path::Path;

use luna_core::tags::{TagStore, PALETTE};

#[test]
fn parses_toggles_and_persists_tags() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("tags.db");
    let mut s = TagStore::parse(
        "# comment\n\nred\tD:\\Work\\Spec.pdf\nunknown\tD:\\x\nblue\td:\\work\\spec.pdf\nred\tD:\\work\\spec.pdf\n",
    );
    assert_eq!(s.tags_for(r"d:\work\spec.pdf"), vec!["red", "blue"]);
    assert_eq!(s.count("red"), 1);
    assert_eq!(s.paths_with("BLUE"), vec![r"d:\work\spec.pdf"]);

    assert!(!s.toggle(r"D:\WORK\SPEC.PDF", "red"));
    assert!(s.toggle(r"D:\Work\Notes.md", "green"));
    assert_eq!(s.tags_for(r"D:\Work\Spec.pdf"), vec!["blue"]);
    assert_eq!(s.tags_for(r"D:\Work\Notes.md"), vec!["green"]);

    s.save(&db).unwrap();
    assert_eq!(TagStore::load(&db), s);
}

#[test]
fn creates_updates_reorders_merges_and_deletes_tags() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("tags.db");
    let mut s = TagStore::load(&db);
    assert_eq!(s.defs().len(), 6);

    let created = s.create_tag("  Hoa\tDon \n", PALETTE[4]).unwrap();
    assert_eq!(created.id, "t1");
    assert_eq!(created.name, "Hoa Don");
    assert!(s.toggle(r"D:\Work\Bill.pdf", &created.id));
    assert!(s.toggle(r"D:\Work\Shared.pdf", &created.id));
    assert!(s.toggle(r"D:\Work\Shared.pdf", "blue"));

    assert!(s.update_tag(&created.id, "QuanTrong", PALETTE[7]));
    assert_eq!(s.def(&created.id).unwrap().name, "QuanTrong");
    assert_eq!(s.colors_for(r"D:\Work\Bill.pdf"), vec![PALETTE[7]]);

    // Reorder tag up/down
    let pos_before = s.defs().iter().position(|d| d.id == created.id).unwrap();
    assert!(s.move_tag(&created.id, -1));
    assert_eq!(
        s.defs().iter().position(|d| d.id == created.id),
        Some(pos_before - 1)
    );

    // Merge created -> blue: migrates Bill.pdf, deduplicates Shared.pdf, deletes source
    let moved = s.merge_tags(&created.id, "blue");
    assert_eq!(moved, 1);
    assert!(s.def(&created.id).is_none());
    assert!(s.has(r"D:\Work\Bill.pdf", "blue"));
    assert_eq!(s.count("blue"), 2);

    s.save(&db).unwrap();
    let reloaded = TagStore::load(&db);
    assert_eq!(reloaded, s);

    let ids: Vec<String> = s.defs().iter().map(|d| d.id.clone()).collect();
    for id in ids {
        assert!(s.delete_tag(&id));
    }
    assert!(s.defs().is_empty());
    let _ = Path::new("tags.db");
}
