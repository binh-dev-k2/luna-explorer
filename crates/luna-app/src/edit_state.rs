//! State container and keyboard action mapping for `edit_ctl.rs`.

use super::super::*;
use crate::textfield::{FieldView, Key, TextField};

pub(super) enum Target {
    /// `ext` is the hidden extension appended on commit (empty when extensions show).
    Rename {
        name: String,
        index: usize,
        ext: String,
    },
    Address,
}

/// Tab completion of the last path segment, cycling through matching subfolders.
pub(super) struct Completion {
    pub(super) dir: String,
    pub(super) matches: Vec<String>,
    pub(super) current: Option<usize>,
}

#[derive(Default)]
pub(in super::super) struct EditState {
    pub(super) active: Option<(Target, TextField)>,
    pub(super) view: FieldView,
    pub(super) complete: Option<Completion>,
    pub after_rename: Option<String>,
    pub rename_when_listed: Option<String>,
    pub dragging: bool,
    pub suggest: Vec<String>,
    pub pick: Option<usize>,
}

impl EditState {
    pub fn rename_view(&self) -> Option<(usize, &FieldView)> {
        match &self.active {
            Some((Target::Rename { index, .. }, _)) => Some((*index, &self.view)),
            _ => None,
        }
    }

    pub fn address_view(&self) -> Option<&FieldView> {
        matches!(self.active, Some((Target::Address, _))).then_some(&self.view)
    }

    pub fn address_text(&self) -> Option<&str> {
        match &self.active {
            Some((Target::Address, field)) => Some(field.text()),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.dragging = false;
        self.suggest.clear();
        self.pick = None;
        self.active = None;
        self.complete = None;
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }
}

pub(in super::super) fn key_of(vk: VIRTUAL_KEY, ctrl: bool) -> Option<Key> {
    let letter = |c: u8| ctrl && vk.0 == u16::from(c);
    Some(match vk {
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_BACK => Key::Back,
        VK_DELETE => Key::Delete,
        VK_RETURN => Key::Enter,
        VK_ESCAPE => Key::Escape,
        VK_TAB => Key::Tab,
        _ if letter(b'A') => Key::SelectAll,
        _ if letter(b'C') => Key::Copy,
        _ if letter(b'X') => Key::Cut,
        _ if letter(b'V') => Key::Paste,
        _ => return None,
    })
}
