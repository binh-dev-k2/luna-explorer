//! Tests for the single-line text field.

use super::*;

fn press(f: &mut TextField, k: Key, ctrl: bool, shift: bool) -> FieldKey {
    f.key(k, ctrl, shift, || Some("XY".to_owned()), |_| {})
}

#[test]
fn typing_replaces_selection_and_moves_caret() {
    let mut f = TextField::new("hello");
    f.insert("bye");
    assert_eq!((f.text(), f.caret()), ("bye", 3));
    press(&mut f, Key::Left, false, false);
    f.insert("ê");
    assert_eq!(f.text(), "byêe");
    assert_eq!(f.prefix(3), "byê");
}

#[test]
fn backspace_delete_and_word_variants() {
    let mut f = TextField::new("my big file.txt");
    press(&mut f, Key::End, false, false);
    press(&mut f, Key::Back, true, false);
    assert_eq!(f.text(), "my big file.");
    press(&mut f, Key::Home, false, false);
    press(&mut f, Key::Delete, true, false);
    assert_eq!(f.text(), "big file.");
    press(&mut f, Key::Delete, false, false);
    assert_eq!(f.text(), "ig file.");
    press(&mut f, Key::Back, false, false);
    assert_eq!(f.text(), "ig file.", "backspace at start is a no-op");
}

#[test]
fn shift_extends_and_clipboard_keys() {
    let mut f = TextField::new("abcdef");
    press(&mut f, Key::Home, false, false);
    press(&mut f, Key::Right, false, true);
    press(&mut f, Key::Right, false, true);
    assert_eq!(f.selected_text(), "ab");
    let mut copied = String::new();
    let r = f.key(Key::Cut, true, false, || None, |s| copied = s.to_owned());
    assert_eq!(
        (r, copied.as_str(), f.text()),
        (FieldKey::Edited, "ab", "cdef")
    );
    press(&mut f, Key::Paste, true, false);
    assert_eq!(f.text(), "XYcdef");
    press(&mut f, Key::SelectAll, true, false);
    assert_eq!(f.selection(), Some((0, 6)));
    assert_eq!(press(&mut f, Key::Enter, false, false), FieldKey::Commit);
}

#[test]
fn paste_flattens_line_breaks() {
    let mut f = TextField::default();
    f.insert("a\r\nb\tc");
    assert_eq!(f.text(), "a  bc");
}

#[test]
fn view_scrolls_to_keep_the_caret_visible() {
    let mut f = TextField::new("abcdefghij");
    let v = f.view(50.0, |t| t.chars().count() as f32 * 10.0);
    assert_eq!(
        (v.caret_x, v.sel, v.shift),
        (100.0, Some((0.0, 100.0)), 52.0)
    );
    f.key(Key::Home, false, false, || None, |_| {});
    assert_eq!(f.view(50.0, |t| t.len() as f32 * 10.0).shift, 0.0);
}

#[test]
fn mouse_positions_and_words() {
    let f = TextField::new("my big file.txt");
    let m = |t: &str| t.chars().count() as f32 * 10.0;
    assert_eq!(f.index_at(34.0, m), 3);
    assert_eq!(f.index_at(-5.0, m), 0);
    assert_eq!(f.index_at(999.0, m), 15);
    assert_eq!(f.word_at(4), (3, 6));
    assert_eq!(f.word_at(12), (12, 15));
    let mut g = TextField::new("abc");
    g.select(1, 1);
    g.drag_to(3);
    assert_eq!(g.selection(), Some((1, 3)));
}

#[test]
fn rename_selects_the_stem() {
    assert_eq!(stem_len("report.final.txt", false), 12);
    assert_eq!(stem_len(".gitignore", false), 10);
    assert_eq!(stem_len("noext", false), 5);
    assert_eq!(stem_len("my.folder", true), 9);
}
