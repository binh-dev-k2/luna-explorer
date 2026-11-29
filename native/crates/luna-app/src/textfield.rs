//! A single-line text field: caret, selection, word jumps and clipboard. Shared by inline
//! rename and the typed address bar. Positions are in chars, never splitting a code point.

/// What a key did to the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKey {
    /// Text changed.
    Edited,
    /// Only caret or selection moved.
    Moved,
    Commit,
    Cancel,
    /// Tab (address bar completion).
    Complete,
}

/// Keys the field understands (decoupled from Win32 virtual-key codes for tests).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Home,
    End,
    Back,
    Delete,
    Enter,
    Escape,
    Tab,
    /// Ctrl+A / C / X / V.
    SelectAll,
    Copy,
    Cut,
    Paste,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextField {
    text: String,
    caret: usize,
    anchor: usize,
}

fn is_sep(c: char) -> bool {
    c.is_whitespace() || "\\/.-_,;".contains(c)
}

impl TextField {
    /// A field holding `text` with everything selected.
    pub fn new(text: &str) -> Self {
        let n = text.chars().count();
        Self {
            text: text.to_owned(),
            caret: n,
            anchor: 0,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    /// Byte offset of char position `i`.
    fn byte(&self, i: usize) -> usize {
        self.text
            .char_indices()
            .nth(i)
            .map_or(self.text.len(), |(b, _)| b)
    }

    /// Text before char position `i` (for measuring caret and selection x).
    pub fn prefix(&self, i: usize) -> &str {
        &self.text[..self.byte(i)]
    }

    #[cfg(test)]
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// Selected char range, if any.
    pub fn selection(&self) -> Option<(usize, usize)> {
        (self.caret != self.anchor)
            .then(|| (self.caret.min(self.anchor), self.caret.max(self.anchor)))
    }

    pub fn select(&mut self, from: usize, to: usize) {
        let n = self.len();
        self.anchor = from.min(n);
        self.caret = to.min(n);
    }

    pub fn selected_text(&self) -> String {
        self.selection()
            .map(|(a, b)| self.text[self.byte(a)..self.byte(b)].to_owned())
            .unwrap_or_default()
    }

    /// Replaces the whole text, caret at the end.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_owned();
        self.caret = self.len();
        self.anchor = self.caret;
    }

    /// Types `s` over the selection. Line breaks become spaces (single-line field).
    pub fn insert(&mut self, s: &str) {
        let clean: String = s
            .chars()
            .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
            .filter(|c| !c.is_control())
            .collect();
        let (a, b) = self.selection().unwrap_or((self.caret, self.caret));
        let (ba, bb) = (self.byte(a), self.byte(b));
        self.text.replace_range(ba..bb, &clean);
        self.caret = a + clean.chars().count();
        self.anchor = self.caret;
    }

    fn word_left(&self, from: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = from;
        while i > 0 && is_sep(chars[i - 1]) {
            i -= 1;
        }
        while i > 0 && !is_sep(chars[i - 1]) {
            i -= 1;
        }
        i
    }

    fn word_right(&self, from: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = from;
        while i < chars.len() && !is_sep(chars[i]) {
            i += 1;
        }
        while i < chars.len() && is_sep(chars[i]) {
            i += 1;
        }
        i
    }

    fn move_to(&mut self, to: usize, extend: bool) {
        self.caret = to.min(self.len());
        if !extend {
            self.anchor = self.caret;
        }
    }

    /// Deletes the selection or the range from the caret to `to`.
    fn delete_to(&mut self, to: usize) {
        if self.selection().is_none() {
            self.anchor = to;
        }
        self.insert("");
    }

    /// Applies an editing/navigation key. Clipboard text comes from `paste` (lazily) and copied
    /// text goes to `copy`.
    pub fn key(
        &mut self,
        key: Key,
        ctrl: bool,
        shift: bool,
        paste: impl FnOnce() -> Option<String>,
        copy: impl FnOnce(&str),
    ) -> FieldKey {
        let sel = self.selection();
        match key {
            Key::Enter => FieldKey::Commit,
            Key::Escape => FieldKey::Cancel,
            Key::Tab => FieldKey::Complete,
            Key::Left => {
                let to = match (sel, shift, ctrl) {
                    (Some((a, _)), false, false) => a,
                    (_, _, true) => self.word_left(self.caret),
                    _ => self.caret.saturating_sub(1),
                };
                self.move_to(to, shift);
                FieldKey::Moved
            }
            Key::Right => {
                let to = match (sel, shift, ctrl) {
                    (Some((_, b)), false, false) => b,
                    (_, _, true) => self.word_right(self.caret),
                    _ => self.caret + 1,
                };
                self.move_to(to, shift);
                FieldKey::Moved
            }
            Key::Home => {
                self.move_to(0, shift);
                FieldKey::Moved
            }
            Key::End => {
                self.move_to(self.len(), shift);
                FieldKey::Moved
            }
            Key::Back => {
                let to = if ctrl {
                    self.word_left(self.caret)
                } else {
                    self.caret.saturating_sub(1)
                };
                self.delete_to(to);
                FieldKey::Edited
            }
            Key::Delete => {
                let to = if ctrl {
                    self.word_right(self.caret)
                } else {
                    (self.caret + 1).min(self.len())
                };
                self.delete_to(to);
                FieldKey::Edited
            }
            Key::SelectAll => {
                self.select(0, self.len());
                FieldKey::Moved
            }
            Key::Copy | Key::Cut => {
                if sel.is_none() {
                    return FieldKey::Moved;
                }
                copy(&self.selected_text());
                if key == Key::Cut {
                    self.insert("");
                    return FieldKey::Edited;
                }
                FieldKey::Moved
            }
            Key::Paste => match paste() {
                Some(t) => {
                    self.insert(&t);
                    FieldKey::Edited
                }
                None => FieldKey::Moved,
            },
        }
    }
}

/// Pixel geometry of a field for painting (x relative to the start of the text).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldView {
    pub text: String,
    pub caret_x: f32,
    pub sel: Option<(f32, f32)>,
    /// Horizontal scroll so the caret stays inside `avail` pixels.
    pub shift: f32,
}

impl TextField {
    /// Measures caret/selection with `measure` (text width in pixels) for a box `avail` wide.
    pub fn view(&self, avail: f32, measure: impl Fn(&str) -> f32) -> FieldView {
        let caret_x = measure(self.prefix(self.caret));
        let sel = self
            .selection()
            .map(|(a, b)| (measure(self.prefix(a)), measure(self.prefix(b))));
        FieldView {
            text: self.text.clone(),
            caret_x,
            sel,
            shift: (caret_x + 2.0 - avail).max(0.0),
        }
    }
}

/// Char position of the name part before the extension ("report.final.txt" → before ".txt";
/// folders and dot-files select everything).
pub fn stem_len(name: &str, is_dir: bool) -> usize {
    let n = name.chars().count();
    if is_dir {
        return n;
    }
    match name.rfind('.') {
        Some(0) | None => n,
        Some(b) => name[..b].chars().count(),
    }
}

#[cfg(test)]
mod tests {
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
    fn rename_selects_the_stem() {
        assert_eq!(stem_len("report.final.txt", false), 12);
        assert_eq!(stem_len(".gitignore", false), 10);
        assert_eq!(stem_len("noext", false), 5);
        assert_eq!(stem_len("my.folder", true), 9);
    }
}
