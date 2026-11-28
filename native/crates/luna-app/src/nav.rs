//! Back/forward navigation history.

#[derive(Default, Debug)]
pub struct History {
    back: Vec<String>,
    forward: Vec<String>,
}

impl History {
    /// Records leaving `from` for a new location (clears the forward stack).
    pub fn visit(&mut self, from: String) {
        if self.back.last() != Some(&from) {
            self.back.push(from);
        }
        self.forward.clear();
    }

    pub fn go_back(&mut self, current: String) -> Option<String> {
        let target = self.back.pop()?;
        self.forward.push(current);
        Some(target)
    }

    pub fn go_forward(&mut self, current: String) -> Option<String> {
        let target = self.forward.pop()?;
        self.back.push(current);
        Some(target)
    }

    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::History;

    #[test]
    fn back_forward_round_trip() {
        let mut h = History::default();
        h.visit("A".into());
        h.visit("B".into());
        assert_eq!(h.go_back("C".into()).as_deref(), Some("B"));
        assert_eq!(h.go_back("B".into()).as_deref(), Some("A"));
        assert!(!h.can_back());
        assert_eq!(h.go_forward("A".into()).as_deref(), Some("B"));
        h.visit("B".into());
        assert!(!h.can_forward());
    }
}
