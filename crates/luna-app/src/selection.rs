//! Explorer-style multi-selection: click, Ctrl+click toggle, Shift+click range from the anchor,
//! Ctrl+Shift additive range, select all. `focus` is the keyboard cursor.

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Selection {
    marks: Vec<bool>,
    count: usize,
    pub anchor: Option<usize>,
    pub focus: Option<usize>,
}

impl Selection {
    /// Clears everything and sizes for `n` rows.
    pub fn reset(&mut self, n: usize) {
        self.marks = vec![false; n];
        self.count = 0;
        self.anchor = None;
        self.focus = None;
    }

    /// Grows to `n` rows (new rows unselected) when a listing batch arrives.
    pub fn grow(&mut self, n: usize) {
        if n > self.marks.len() {
            self.marks.resize(n, false);
        }
    }

    /// Number of rows this selection covers.
    pub fn capacity(&self) -> usize {
        self.marks.len()
    }

    pub fn contains(&self, i: usize) -> bool {
        self.marks.get(i).copied().unwrap_or(false)
    }

    pub fn count(&self) -> usize {
        self.count
    }

    fn set(&mut self, i: usize, on: bool) {
        if let Some(m) = self.marks.get_mut(i) {
            if *m != on {
                *m = on;
                if on {
                    self.count += 1;
                } else {
                    self.count -= 1;
                }
            }
        }
    }

    fn clear_marks(&mut self) {
        self.marks.iter_mut().for_each(|m| *m = false);
        self.count = 0;
    }

    /// Plain click / arrow key: select only `i`.
    pub fn click(&mut self, i: usize) {
        self.clear_marks();
        self.set(i, true);
        self.anchor = Some(i);
        self.focus = Some(i);
    }

    /// Ctrl+click: toggle `i`, moving the anchor there.
    pub fn toggle(&mut self, i: usize) {
        let on = !self.contains(i);
        self.set(i, on);
        self.anchor = Some(i);
        self.focus = Some(i);
    }

    /// Shift+click / Shift+arrow: range from the anchor to `i`. `additive` keeps other marks (Ctrl).
    pub fn extend_to(&mut self, i: usize, additive: bool) {
        let anchor = self.anchor.unwrap_or(i);
        if !additive {
            self.clear_marks();
        }
        let (a, b) = if anchor <= i {
            (anchor, i)
        } else {
            (i, anchor)
        };
        for k in a..=b {
            self.set(k, true);
        }
        self.anchor = Some(anchor);
        self.focus = Some(i);
    }

    pub fn select_all(&mut self) {
        self.marks.iter_mut().for_each(|m| *m = true);
        self.count = self.marks.len();
        if self.focus.is_none() && !self.marks.is_empty() {
            self.focus = Some(0);
            self.anchor = Some(0);
        }
    }

    /// The selected index when exactly one row is selected.
    pub fn single(&self) -> Option<usize> {
        if self.count != 1 {
            return None;
        }
        self.focus
            .filter(|&f| self.contains(f))
            .or_else(|| self.marks.iter().position(|&m| m))
    }

    /// Selected indices in ascending order.
    pub fn indices(&self) -> Vec<usize> {
        self.marks
            .iter()
            .enumerate()
            .filter_map(|(i, &m)| m.then_some(i))
            .collect()
    }

    /// Captures the currently selected and focused entry names before a listing reload/complete.
    pub fn snapshot_names(
        &self,
        entries: &[luna_core::FileEntry],
    ) -> (Vec<String>, Option<String>) {
        let names = self
            .indices()
            .into_iter()
            .filter_map(|i| entries.get(i).map(|e| e.name.clone()))
            .collect();
        let focus = self
            .focus
            .and_then(|i| entries.get(i).map(|e| e.name.clone()));
        (names, focus)
    }

    /// Restores selection and focus by matching item names against `entries`.
    pub fn restore_named(
        &mut self,
        entries: &[luna_core::FileEntry],
        names: &[String],
        focus: Option<&str>,
    ) -> Option<usize> {
        self.reset(entries.len());
        let find = |name: &str| {
            entries
                .iter()
                .position(|e| e.name.eq_ignore_ascii_case(name))
        };
        for n in names {
            if let Some(i) = find(n) {
                self.toggle(i);
            }
        }
        let focus_idx = focus.and_then(find);
        if let Some(f) = focus_idx {
            self.focus = Some(f);
            self.anchor = Some(f);
        }
        focus_idx
    }
}

#[cfg(test)]
mod tests {
    use super::Selection;

    fn sel(n: usize) -> Selection {
        let mut s = Selection::default();
        s.reset(n);
        s
    }

    #[test]
    fn click_toggle_and_single() {
        let mut s = sel(10);
        s.click(3);
        assert_eq!((s.count(), s.single()), (1, Some(3)));
        s.toggle(5);
        assert_eq!(s.indices(), vec![3, 5]);
        assert_eq!(s.single(), None);
        s.toggle(5);
        assert_eq!(s.single(), Some(3));
        s.click(7);
        assert_eq!(s.indices(), vec![7]);
    }

    #[test]
    fn shift_ranges_keep_anchor() {
        let mut s = sel(10);
        s.click(4);
        s.extend_to(7, false);
        assert_eq!(s.indices(), vec![4, 5, 6, 7]);
        s.extend_to(2, false);
        assert_eq!(s.indices(), vec![2, 3, 4]);
        assert_eq!((s.anchor, s.focus), (Some(4), Some(2)));
        s.toggle(9);
        s.extend_to(8, true);
        assert_eq!(s.indices(), vec![2, 3, 4, 8, 9]);
    }

    #[test]
    fn select_all_grow_and_bounds() {
        let mut s = sel(3);
        s.select_all();
        assert_eq!((s.count(), s.focus), (3, Some(0)));
        s.grow(5);
        assert!(!s.contains(4));
        assert_eq!(s.count(), 3);
        s.click(99);
        assert_eq!(s.count(), 0);
        assert!(!s.contains(99));
    }
}
