//! Text editing in place: F2 inline rename on the row, and typing a path into the address bar
//! (Ctrl+L, Alt+D, F4 or a click on its empty part). Both share [`TextField`].

use super::*;
use crate::textfield::{stem_len, FieldKey, FieldView, Key, TextField};
use luna_core::{clipboard, ops};
use luna_ui::measure;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_F2, VK_F4};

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
struct Completion {
    dir: String,
    matches: Vec<String>,
    /// Match shown last (`None` before the first Tab).
    current: Option<usize>,
}

#[derive(Default)]
pub(super) struct EditState {
    active: Option<(Target, TextField)>,
    /// Geometry of the active field for painting.
    view: FieldView,
    complete: Option<Completion>,
    /// New name to select once a rename finished and the folder reloaded.
    pub after_rename: Option<String>,
    /// Start renaming this entry once the listing has it (New folder).
    pub rename_when_listed: Option<String>,
    /// Mouse is selecting text inside the field.
    pub dragging: bool,
    /// Address-bar suggestions and the highlighted one.
    pub suggest: Vec<String>,
    pub pick: Option<usize>,
}

impl EditState {
    /// The row being renamed, for row painting.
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

    /// Drops any edit without repainting (navigation repaints everything anyway).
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

pub(super) fn key_of(vk: VIRTUAL_KEY, ctrl: bool) -> Option<Key> {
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

impl App {
    /// Keys while editing, plus the keys that start editing. `None` = not an edit key.
    pub(super) fn edit_key(
        &mut self,
        vk: VIRTUAL_KEY,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> Option<Result<bool>> {
        if !self.edit.is_active() {
            let address = (ctrl && vk.0 == u16::from(b'L'))
                || (alt && vk.0 == u16::from(b'D'))
                || vk == VK_F4;
            return match () {
                () if vk == VK_F2 && !ctrl && !alt => Some(self.start_rename().map(|()| true)),
                () if address => Some(self.start_address().map(|()| true)),
                () => None,
            };
        }
        if let Some(r) = self.suggest_key(vk) {
            return Some(r);
        }
        // Every other key is swallowed so file shortcuts never act while typing.
        let Some(key) = key_of(vk, ctrl) else {
            return Some(Ok(true));
        };
        let hwnd = self.hwnd;
        let result = {
            let (_, field) = self.edit.active.as_mut()?;
            field.key(
                key,
                ctrl,
                shift,
                || clipboard::get_text(hwnd),
                |t| {
                    // Copy failures leave the clipboard unchanged; nothing to report.
                    let _ = clipboard::set_text(hwnd, t);
                },
            )
        };
        let done = match result {
            FieldKey::Edited => {
                self.edit.complete = None;
                self.refresh_suggestions();
                self.edit_changed()
            }
            FieldKey::Moved => self.edit_changed(),
            FieldKey::Commit => self.commit_edit(),
            FieldKey::Cancel => self.end_edit(),
            FieldKey::Complete => self.complete_address(shift),
        };
        Some(done.map(|()| true))
    }

    pub(super) fn edit_char(&mut self, ch: char) -> Result<bool> {
        if ch.is_control() {
            return Ok(true);
        }
        if let Some((_, field)) = self.edit.active.as_mut() {
            field.insert(ch.encode_utf8(&mut [0; 4]));
        }
        self.edit.complete = None;
        self.refresh_suggestions();
        self.edit_changed().map(|()| true)
    }

    /// A click while editing: inside the field it is swallowed (`true`); elsewhere rename
    /// commits and the address bar cancels, then the click proceeds.
    pub(super) fn edit_click(&mut self, x: f32, y: f32, double: bool) -> Result<bool> {
        let inside = match &self.edit.active {
            None => return Ok(false),
            Some((Target::Rename { index, .. }, _)) => {
                self.hit(x, y) == Hit::List
                    && self.item_at(x, y - self.scene.list_top() as f32) == Some(*index)
            }
            Some((Target::Address, _)) => {
                if let Some(i) = self.suggest_at(x, y) {
                    return self.pick_suggestion(i).map(|()| true);
                }
                matches!(self.hit(x, y), Hit::Address | Hit::Crumb(_))
            }
        };
        if inside {
            return self.field_press(x, double).map(|()| true);
        }
        match self.edit.active {
            Some((Target::Rename { .. }, _)) => self.commit_edit()?,
            _ => self.end_edit()?,
        }
        Ok(false)
    }

    /// F2: edit the focused (or single selected) entry's name, stem pre-selected.
    pub(super) fn start_rename(&mut self) -> Result<()> {
        if self.guard_zip_writable() {
            return self.render();
        }
        let Some(index) = self.sel.single().or(self.sel.focus) else {
            return Ok(());
        };
        let Some(e) = self
            .model
            .entries
            .get(index)
            .filter(|_| !self.is_home() && !self.is_recycle())
        else {
            return Ok(());
        };
        if e.name.contains('\\') {
            // A search result from a subfolder: rename it where it lives.
            self.flash = Some("Open its folder to rename this item".to_owned());
            self.dirty_status = true;
            return self.render();
        }
        // With extensions hidden only the shown name is edited; the extension is kept.
        let shown = crate::display::shown_name(&e.name, e.is_dir);
        let ext = e.name[shown.len()..].to_owned();
        let mut field = TextField::new(shown);
        if ext.is_empty() {
            field.select(0, stem_len(&e.name, e.is_dir));
        }
        let name = e.name.clone();
        self.end_edit()?;
        self.focus_search(false);
        self.edit.active = Some((Target::Rename { name, index, ext }, field));
        self.start_animation();
        if let Some(row) = self.row_of(index) {
            self.vp.ensure_visible(row);
        }
        self.edit_changed()
    }

    /// Ctrl+L / Alt+D / F4: type a path; the current one starts selected.
    pub(super) fn start_address(&mut self) -> Result<()> {
        let text = if self.is_home() || self.is_recycle() {
            String::new()
        } else {
            path::display(&self.model.path)
        };
        self.end_edit()?;
        self.focus_search(false);
        self.edit.active = Some((Target::Address, TextField::new(&text)));
        self.edit_changed()
    }

    /// Re-measures the field and repaints what shows it.
    fn edit_changed(&mut self) -> Result<()> {
        let s = self.scene.scale;
        let pad = 2.0 * paint::FIELD_PAD_DIP * s;
        let (avail, rename_row) = match &self.edit.active {
            None => return self.render(),
            Some((Target::Rename { index, .. }, _)) => {
                let w = match self.view {
                    crate::layout::View::Details | crate::layout::View::Columns => {
                        let c = crate::layout::columns(self.scene.list_w() as f32, s);
                        c.name.1 - c.name.0 + 6.0 * s
                    }
                    crate::layout::View::Grid => self.grid().tile_w - 8.0 * s,
                };
                (w - pad, Some(*index))
            }
            Some((Target::Address, _)) => {
                let (a, b) = crate::layout::address_bar_x(self.scene.width as f32, s);
                (b - a - pad, None)
            }
        };
        let (dwrite, font) = (&self.gpu.dwrite, &self.fonts.body);
        if let Some((_, field)) = &self.edit.active {
            self.edit.view = field.view(avail, |t| measure(dwrite, font, t).unwrap_or(0.0));
        }
        match rename_row {
            Some(i) => self.repaint_rows(&[i])?,
            None => self.dirty_toolbar = true,
        }
        self.paint_suggestions()?;
        self.render()
    }

    /// Leaves editing without applying anything.
    pub(super) fn end_edit(&mut self) -> Result<()> {
        self.edit.complete = None;
        if !self.edit.suggest.is_empty() {
            self.edit.suggest.clear();
            self.edit.pick = None;
            self.paint_suggestions()?;
        }
        match self.edit.active.take() {
            None => Ok(()),
            Some((Target::Rename { index, .. }, _)) => {
                self.repaint_rows(&[index])?;
                self.render()
            }
            Some((Target::Address, _)) => {
                self.dirty_toolbar = true;
                self.render()
            }
        }
    }

    fn commit_edit(&mut self) -> Result<()> {
        let Some((target, field)) = &self.edit.active else {
            return Ok(());
        };
        let text = field.text().to_owned();
        match target {
            Target::Address => {
                self.end_edit()?;
                self.go_to_typed(&text);
                self.render()
            }
            Target::Rename { name, ext, .. } => {
                let old = name.clone();
                let text = format!("{text}{ext}");
                match ops::validate_name(&text) {
                    Err(msg) => {
                        self.flash = Some(msg.to_owned());
                        self.dirty_status = true;
                        self.render()
                    }
                    Ok(new) if new == old => self.end_edit(),
                    Ok(new) => {
                        self.end_edit()?;
                        self.rename_in_background(path::join(&self.model.path, &old), new);
                        Ok(())
                    }
                }
            }
        }
    }

    /// Renames on an STA worker (the copy engine may show conflict dialogs); the result comes
    /// back like any other file operation.
    fn rename_in_background(&mut self, full: String, new: String) {
        self.edit.after_rename = Some(new.clone());
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: The copy engine needs an STA; this thread owns its COM lifetime.
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let owner = HWND(hwnd as *mut c_void);
            let msg = match ops::rename_tracked(&full, &new, Some(owner), true) {
                Err(ref e) if luna_core::elevate::is_access_denied(e) => OpResult::AccessDenied {
                    job: luna_core::elevate::AdminJob::Rename {
                        path: full,
                        new_name: new,
                    },
                    error: e.to_string(),
                },
                result => OpResult::Normal {
                    label: None,
                    result,
                    select: None,
                },
            };
            // A closed receiver only means the window is gone.
            let _ = tx.send(msg);
            if init.is_ok() {
                // SAFETY: Balances the successful CoInitializeEx above.
                unsafe { CoUninitialize() };
            }
            // SAFETY: Posting to our window from the worker.
            let _ = unsafe { PostMessageW(Some(owner), WM_OPDONE, WPARAM(0), LPARAM(0)) };
        });
    }

    /// After a listing completed: keep the rename on its entry (by name) and start a pending
    /// rename of a freshly created folder.
    pub(super) fn edit_after_listing(&mut self) -> Result<()> {
        let find = |m: &DirModel, n: &str| m.entries.iter().position(|e| e.name == n);
        if let Some((Target::Rename { name, index, .. }, _)) = &mut self.edit.active {
            match find(&self.model, name) {
                Some(i) => *index = i,
                None => self.edit.active = None,
            }
        }
        if let Some(name) = self.edit.rename_when_listed.take() {
            if let Some(i) = find(&self.model, &name) {
                self.sel.reset(self.model.entries.len());
                self.sel.click(i);
                return self.start_rename();
            }
        }
        Ok(())
    }
}

#[path = "edit_mouse.rs"]
mod edit_mouse;
#[path = "edit_path.rs"]
mod edit_path;
#[path = "suggest_ctl.rs"]
mod suggest_ctl;
