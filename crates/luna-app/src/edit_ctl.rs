//! Text editing in place: F2 inline rename on the row, and typing a path into the address bar
//! (Ctrl+L, Alt+D, F4 or a click on its empty part). Both share [`TextField`].

use super::*;
use crate::textfield::{stem_len, FieldKey, TextField};
use luna_core::{clipboard, ops};
use luna_ui::measure;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_F2, VK_F4};

#[path = "edit_state.rs"]
mod state;
pub(super) use state::{key_of, EditState};
use state::{Completion, Target};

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
                || (!alt && !ctrl && vk == VK_F4);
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
            return self.request_frame_ok();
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
            return self.request_frame_ok();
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
            None => return self.request_frame_ok(),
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
            Some(i) => self.queue_row_repaint(&[i]),
            None => self.dirty_toolbar = true,
        }
        self.paint_suggestions()?;
        self.request_frame_ok()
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
                self.queue_row_repaint(&[index]);
                Ok(())
            }
            Some((Target::Address, _)) => {
                self.dirty_toolbar = true;
                self.request_frame_ok()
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
                self.request_frame_ok()
            }
            Target::Rename { name, ext, .. } => {
                let old = name.clone();
                let text = format!("{text}{ext}");
                match ops::validate_name(&text) {
                    Err(msg) => {
                        self.flash = Some(msg.to_owned());
                        self.dirty_status = true;
                        self.request_frame_ok()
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
        if luna_core::wpd_path::is_mtp_path(&full) {
            self.mtp_rename_bg(full, new);
            return;
        }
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
                result => {
                    let stamps = result
                        .as_ref()
                        .map(|(_, c)| ops::capture_stamps(c))
                        .unwrap_or_default();
                    OpResult::Normal {
                        label: None,
                        result,
                        stamps,
                        select: None,
                        start_rename: None,
                    }
                }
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
