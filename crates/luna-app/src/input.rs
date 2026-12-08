//! Keyboard and mouse handling for the main window.

use super::*;

/// `VK_OEM_3`: the ` key (Ctrl+` opens a terminal, as in code editors).
const VK_BACKTICK: u16 = 0xC0;

impl App {
    pub(super) fn on_key(&mut self, vk: VIRTUAL_KEY, alt: bool) -> Result<bool> {
        // SAFETY: Reads the current modifier state of this thread (Ctrl+Alt may arrive on WM_KEYDOWN).
        let (ctrl, shift, alt_held) = unsafe {
            (
                GetKeyState(i32::from(VK_CONTROL.0)) < 0,
                GetKeyState(i32::from(VK_SHIFT.0)) < 0,
                GetKeyState(i32::from(
                    windows::Win32::UI::Input::KeyboardAndMouse::VK_MENU.0,
                )) < 0,
            )
        };
        let alt = alt || alt_held;
        if let Some(r) = self.confirm_key(vk) {
            return r;
        }
        if let Some(r) = self.conflict_key(vk) {
            return r;
        }
        if let Some(r) = self.prompt_key(vk) {
            return r;
        }
        if let Some(r) = self.tool_key(vk, ctrl) {
            return r;
        }
        if let Some(r) = self.menu_key(vk) {
            return r;
        }
        if let Some(r) = self.filter_popup_key(vk) {
            return r;
        }
        if let Some(r) = self.launcher_key(vk, ctrl, shift) {
            return r;
        }
        if let Some(r) = self.tag_editor_key(vk, ctrl, shift) {
            return r;
        }
        if let Some(r) = self
            .edit_key(vk, ctrl, shift, alt)
            .filter(|_| !self.overlay_open())
        {
            return r;
        }
        if let Some(r) = self.settings_key(vk, ctrl) {
            return r;
        }
        if vk == VK_ESCAPE && self.view2.tags.popup.is_some() {
            self.dismiss_tag_popup()?;
            return self.request_frame_ok().map(|()| true);
        }
        if let Some(action) =
            classify_alt_key(vk, ctrl, alt, self.overlay_open(), self.search_active)
        {
            return match action {
                AltKeyAction::GroupWithSelection => self.act(App::create_folder_with_selection),
                AltKeyAction::Properties => self.show_properties().map(|()| true),
                AltKeyAction::Preview => self
                    .toggle_preview()
                    .and_then(|()| self.request_frame_ok())
                    .map(|()| true),
                AltKeyAction::Nav(button) => {
                    self.press(button);
                    self.request_frame_ok().map(|()| true)
                }
                AltKeyAction::PassToSystem => Ok(false),
            };
        }
        if vk == VK_F1 || (self.shortcuts_open && vk == VK_ESCAPE) {
            self.toggle_shortcuts();
            return self.request_frame_ok().map(|()| true);
        }
        if self.shortcuts_open {
            return Ok(true);
        }
        if self.search_active {
            // While typing, file shortcuts (Delete, Ctrl+C, …) must not act on the selection.
            return self.search_key(vk, ctrl).unwrap_or(Ok(false));
        }
        if vk == VK_ESCAPE && self.mtp_cancel_transfer() {
            return self.request_frame_ok().map(|()| true);
        }
        if vk == VK_ESCAPE && self.model.searching.is_some() {
            // Esc in the result list also leaves the recursive search.
            return self.end_deep_search().map(|()| true);
        }
        if self.preview_key(vk) {
            return Ok(true);
        }
        if vk == VK_SPACE && !ctrl && crate::display::opts().quick_preview_space {
            self.toggle_quicklook();
            return Ok(true);
        }
        if ctrl && vk.0 == VK_BACKTICK {
            return self.terminal_here().map(|()| true);
        }
        if ctrl && !shift && vk.0 == u16::from(b'B') {
            return self.toggle_sidebar().map(|()| true);
        }
        if ctrl && vk == VK_OEM_5 {
            if shift {
                return self
                    .swap_split_panes()
                    .and_then(|()| self.request_frame_ok())
                    .map(|()| true);
            }
            return self
                .toggle_split()
                .and_then(|()| self.request_frame_ok())
                .map(|()| true);
        }
        if ctrl && shift && vk.0 == u16::from(b'O') {
            if let Some(i) = self.sel.single().or(self.sel.focus) {
                if let Some(target) = self.entry_full_path(i) {
                    let is_dir = self.model.entries.get(i).is_some_and(|e| e.is_dir);
                    let dest = if is_dir {
                        target
                    } else {
                        path::parent(&target).unwrap_or(target)
                    };
                    return self
                        .open_in_other_pane(dest)
                        .and_then(|()| self.request_frame_ok())
                        .map(|()| true);
                }
            }
        }
        if ctrl && alt && (vk == VK_LEFT || vk == VK_RIGHT) {
            return self
                .step_sidebar_page(if vk == VK_LEFT { -1 } else { 1 })
                .map(|()| true);
        }
        if (vk == VK_F6 || (vk == VK_TAB && !ctrl)) && self.scene.split {
            return self
                .focus_other()
                .and_then(|()| self.request_frame_ok())
                .map(|()| true);
        }
        if let Some(r) = self.tab_key(vk, ctrl) {
            return r;
        }
        if ctrl && shift && vk.0 == u16::from(b'F') {
            return self.start_subfolder_search().map(|()| true);
        }
        if ctrl && (vk.0 == u16::from(b'F') || vk.0 == u16::from(b'E')) {
            self.focus_search(true);
            return self.request_frame_ok().map(|()| true);
        }
        if vk == VK_ESCAPE && !self.model.filter().is_empty() {
            self.focus_search(true);
            return self.search_key(VK_ESCAPE, false).unwrap_or(Ok(true));
        }
        let last = self.vp.count.saturating_sub(1);
        let cur = self.sel.focus;
        let step = if self.view == crate::layout::View::Grid {
            self.grid().cols
        } else {
            1
        };
        let page = self.vp.page_rows() * step;
        let next = match vk {
            VK_RETURN => return self.act(|a| a.open_selected()),
            VK_BACK => return self.act(|a| a.press(Button::Up)),
            VK_F5 if self.scene.split => {
                // SAFETY: Reads the keyboard state of this thread.
                let shift = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
                return self.act(|a| a.transfer_to_other(shift));
            }
            VK_F5 => return self.act(|a| a.press(Button::Refresh)),
            _ if ctrl && vk.0 == u16::from(b'R') => return self.act(|a| a.press(Button::Refresh)),
            _ if ctrl && vk.0 == u16::from(b'H') => {
                let show = !crate::display::opts().hidden;
                return self
                    .apply_choice(crate::settings_panel::Choice::Hidden(show))
                    .map(|()| true);
            }
            VK_DELETE => return self.act(|a| a.delete_selected(shift)),
            _ if ctrl && shift && vk.0 == u16::from(b'6') => {
                return self.act(|a| a.set_view(crate::layout::View::Details))
            }
            _ if ctrl && shift && vk.0 == u16::from(b'2') => {
                return self.act(|a| a.set_view(crate::layout::View::Grid))
            }
            _ if ctrl && shift && vk.0 == u16::from(b'3') => {
                return self.act(|a| a.set_view(crate::layout::View::Columns))
            }
            _ if ctrl && shift && vk.0 == u16::from(b'C') => return self.act(App::copy_paths),
            _ if ctrl && shift && vk.0 == u16::from(b'N') => return self.act(App::create_folder),
            _ if ctrl && vk.0 == u16::from(b'C') => return self.act(|a| a.copy_selected(false)),
            _ if ctrl && vk.0 == u16::from(b'X') => return self.act(|a| a.copy_selected(true)),
            _ if ctrl && vk.0 == u16::from(b'V') => return self.act(App::paste),
            _ if ctrl && shift && vk.0 == u16::from(b'Z') => return self.act(App::redo),
            _ if ctrl && vk.0 == u16::from(b'Z') => return self.act(App::undo),
            _ if ctrl && vk.0 == u16::from(b'Y') => return self.act(App::redo),
            _ if self.is_columns_view() => return self.miller_key(vk),
            _ if self.vp.count == 0 => return Ok(false),
            _ if ctrl && vk.0 == u16::from(b'A') => {
                return self
                    .change_selection(Selection::select_all, None)
                    .map(|()| true)
            }
            VK_DOWN => cur.map_or(0, |c| (c + step).min(last)),
            VK_UP => cur.map_or(0, |c| c.saturating_sub(step)),
            VK_RIGHT if step > 1 => cur.map_or(0, |c| (c + 1).min(last)),
            VK_LEFT if step > 1 => cur.map_or(0, |c| c.saturating_sub(1)),
            VK_NEXT => cur.map_or(0, |c| (c + page).min(last)),
            VK_PRIOR => cur.map_or(0, |c| c.saturating_sub(page)),
            VK_HOME => 0,
            VK_END => last,
            _ => return Ok(false),
        };
        let apply = move |s: &mut Selection| {
            if shift {
                s.extend_to(next, ctrl)
            } else {
                s.click(next)
            }
        };
        self.change_selection(apply, Some(next)).map(|()| true)
    }

    pub(super) fn act(&mut self, f: impl FnOnce(&mut Self)) -> Result<bool> {
        f(self);
        self.request_frame_ok().map(|()| true)
    }

    pub(super) fn on_char(&mut self, ch: char) -> Result<bool> {
        if self.confirm_open() || self.conflict_open() {
            return Ok(true);
        }
        if self.prompt_char(ch) || self.tool_char(ch) {
            return Ok(true);
        }
        if let Some(r) = self.launcher_char(ch) {
            return r;
        }
        if let Some(r) = self.tag_editor_char(ch) {
            return r;
        }
        if self.edit.is_active() {
            return self.edit_char(ch);
        }
        if self.search_active {
            return self.search_char(ch);
        }
        if self.preview_char(ch) {
            return Ok(true);
        }
        if self.is_home() && !ch.is_control() && ch != ' ' && !self.overlay_open() {
            return self.open_launcher_with(ch).map(|()| true);
        }
        // Space toggles the preview pane (handled in on_key); only a running prefix may include it.
        if ch.is_control() || self.model.entries.is_empty() || (ch == ' ' && self.typed.is_empty())
        {
            return Ok(false);
        }
        if self.typed_at.elapsed() > TYPE_RESET {
            self.typed.clear();
        }
        self.typed_at = Instant::now();
        self.typed.push(ch);
        let from = if self.typed.chars().count() == 1 {
            self.sel.focus.unwrap_or(usize::MAX)
        } else {
            self.sel.focus.map_or(0, |s| s.wrapping_sub(1))
        };
        match self.model.find_prefix(&self.typed, from) {
            Some(i) => self
                .change_selection(|s| s.click(i), Some(i))
                .map(|()| true),
            None => Ok(true),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AltKeyAction {
    GroupWithSelection,
    Properties,
    Preview,
    Nav(Button),
    PassToSystem,
}

fn classify_alt_key(
    vk: VIRTUAL_KEY,
    ctrl: bool,
    alt: bool,
    overlay: bool,
    search_active: bool,
) -> Option<AltKeyAction> {
    if !alt {
        return None;
    }
    if ctrl && vk.0 == u16::from(b'N') && !overlay && !search_active {
        return Some(AltKeyAction::GroupWithSelection);
    }
    Some(match vk {
        VK_RETURN => AltKeyAction::Properties,
        VK_LEFT => AltKeyAction::Nav(Button::Back),
        VK_RIGHT => AltKeyAction::Nav(Button::Forward),
        VK_UP => AltKeyAction::Nav(Button::Up),
        _ if vk.0 == u16::from(b'P') => AltKeyAction::Preview,
        _ => AltKeyAction::PassToSystem,
    })
}

#[cfg(test)]
mod tests {
    use super::{classify_alt_key, AltKeyAction};
    use crate::layout::Button;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_F4, VK_LEFT};

    #[test]
    fn ctrl_alt_n_and_alt_system_keys_route_cleanly() {
        let vk_n = VIRTUAL_KEY(u16::from(b'N'));
        assert_eq!(
            classify_alt_key(vk_n, true, true, false, false),
            Some(AltKeyAction::GroupWithSelection)
        );
        assert_eq!(
            classify_alt_key(VK_LEFT, false, true, false, false),
            Some(AltKeyAction::Nav(Button::Back))
        );
        assert_eq!(
            classify_alt_key(VK_F4, false, true, false, false),
            Some(AltKeyAction::PassToSystem)
        );
        assert_eq!(classify_alt_key(vk_n, true, false, false, false), None);
    }
}
