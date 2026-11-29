//! Keyboard and mouse handling for the main window.

use super::*;

/// `VK_OEM_3`: the ` key (Ctrl+` opens a terminal, as in code editors).
const VK_BACKTICK: u16 = 0xC0;

impl App {
    pub(super) fn on_key(&mut self, vk: VIRTUAL_KEY, alt: bool) -> Result<bool> {
        // SAFETY: Reads the current keyboard state of this thread.
        let (ctrl, shift) = unsafe {
            (
                GetKeyState(i32::from(VK_CONTROL.0)) < 0,
                GetKeyState(i32::from(VK_SHIFT.0)) < 0,
            )
        };
        if let Some(r) = self
            .edit_key(vk, ctrl, shift, alt)
            .filter(|_| !self.overlay_open())
        {
            return r;
        }
        if let Some(r) = self.settings_key(vk, ctrl) {
            return r;
        }
        if alt {
            let button = match vk {
                VK_RETURN => {
                    return self.show_properties().map(|()| true);
                }
                VK_LEFT => Button::Back,
                VK_RIGHT => Button::Forward,
                VK_UP => Button::Up,
                _ if vk.0 == u16::from(b'P') => {
                    return self
                        .toggle_preview()
                        .and_then(|()| self.render())
                        .map(|()| true)
                }
                _ => return Ok(false),
            };
            self.press(button);
            return self.render().map(|()| true);
        }
        if vk == VK_F1 || (self.shortcuts_open && vk == VK_ESCAPE) {
            self.toggle_shortcuts();
            return self.render().map(|()| true);
        }
        if self.shortcuts_open {
            return Ok(true);
        }
        if self.search_active {
            // While typing, file shortcuts (Delete, Ctrl+C, …) must not act on the selection.
            return self.search_key(vk, ctrl).unwrap_or(Ok(false));
        }
        if vk == VK_ESCAPE && self.model.searching.is_some() {
            // Esc in the result list also leaves the recursive search.
            return self.end_deep_search().map(|()| true);
        }
        if vk == VK_SPACE && !ctrl {
            return self
                .toggle_preview()
                .and_then(|()| self.render())
                .map(|()| true);
        }
        if ctrl && vk.0 == VK_BACKTICK {
            return self.terminal_here().map(|()| true);
        }
        if ctrl && vk == VK_OEM_5 {
            return self
                .toggle_split()
                .and_then(|()| self.render())
                .map(|()| true);
        }
        if (vk == VK_F6 || (vk == VK_TAB && !ctrl)) && self.scene.split {
            return self
                .focus_other()
                .and_then(|()| self.render())
                .map(|()| true);
        }
        if let Some(r) = self.tab_key(vk, ctrl) {
            return r;
        }
        if ctrl && (vk.0 == u16::from(b'F') || vk.0 == u16::from(b'E')) {
            self.focus_search(true);
            return self.render().map(|()| true);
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
            _ if ctrl && shift && vk.0 == u16::from(b'C') => return self.act(App::copy_paths),
            _ if ctrl && shift && vk.0 == u16::from(b'N') => return self.act(App::create_folder),
            _ if ctrl && vk.0 == u16::from(b'C') => return self.act(|a| a.copy_selected(false)),
            _ if ctrl && vk.0 == u16::from(b'X') => return self.act(|a| a.copy_selected(true)),
            _ if ctrl && vk.0 == u16::from(b'V') => return self.act(App::paste),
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
        self.render().map(|()| true)
    }

    pub(super) fn on_char(&mut self, ch: char) -> Result<bool> {
        if self.edit.is_active() {
            return self.edit_char(ch);
        }
        if self.search_active {
            return self.search_char(ch);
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

    pub(super) fn paint_sidebar(&mut self) -> Result<()> {
        let cur = self.model.path.clone();
        self.scene.paint_sidebar(
            &self.gpu,
            &self.fonts,
            &self.side_items,
            &cur,
            self.side_hover,
        )
    }

    pub(super) fn rebuild_sidebar(&mut self) {
        let items = sidebar::build(
            &self.places,
            &self.prefs.pins,
            &self.drives,
            self.scene.scale,
        );
        let visible = self.scene.height.saturating_sub(self.scene.toolbar_h()) as f32;
        let (items, scroll) = sidebar::scrolled(items, self.side_scroll, visible, self.scene.scale);
        self.side_items = items;
        self.side_scroll = scroll;
        let input = home::Input {
            places: &self.places,
            drives: &self.drives,
            recent: &self.recent,
            now: luna_core::format::now_filetime(),
        };
        let height =
            self.scene
                .height
                .saturating_sub(self.scene.toolbar_h() + self.scene.status_h()) as f32;
        let (cards, sections) =
            home::build(&input, self.scene.list_w() as f32, height, self.scene.scale);
        self.home_cards = cards;
        self.home_sections = sections;
    }

    /// Clickable sidebar item under a window point.
    pub(super) fn sidebar_hit(&self, x: f32, y: f32) -> Option<usize> {
        let top = self.scene.toolbar_h() as f32;
        if y < top || x < 0.0 || x >= self.scene.sidebar_w as f32 {
            return None;
        }
        sidebar::hit(&self.side_items, y - top)
    }

    /// Toolbar uses window coordinates; header/list use coordinates right of the sidebar.
    pub(super) fn hit(&self, x: f32, y: f32) -> Hit {
        let s = self.scene.scale;
        let lx = x - self.scene.sidebar_w as f32;
        if y >= self.scene.height.saturating_sub(self.scene.status_h()) as f32 && lx >= 0.0 {
            let w = self.scene.content_w() as f32;
            let (sa, sb) = crate::layout::split_button_x(w, s);
            if lx >= sa && lx < sb {
                return Hit::SplitToggle;
            }
            let (pa, pb) = crate::layout::preview_button_x(w, s);
            if lx >= pa && lx < pb {
                return Hit::PreviewToggle;
            }
            return crate::layout::VIEWS
                .iter()
                .enumerate()
                .find(|(i, _)| {
                    let (a, b) = crate::layout::view_button_x(*i, w, s);
                    lx >= a && lx < b
                })
                .map_or(Hit::Nothing, |(_, v)| Hit::ViewButton(*v));
        }
        let tabs_h = self.scene.tabs_h() as f32;
        if y < tabs_h {
            let strip = crate::tabstrip::layout(self.tabs.len(), self.scene.width as f32, s);
            return crate::tabstrip::hit(&strip, x, s).map_or(Hit::Nothing, Hit::Tab);
        }
        if y < self.scene.toolbar_h() as f32 {
            return hit_test(
                x,
                y - tabs_h,
                self.scene.width as f32,
                s,
                &self.scene.crumbs,
            );
        }
        let lx = x - self.scene.list_x() as f32;
        if lx < 0.0 || lx >= self.scene.list_w() as f32 {
            return Hit::Nothing;
        }
        match hit_test(lx, y - tabs_h, self.scene.list_w() as f32, s, &[]) {
            // The grid header shows sort chips, not columns.
            Hit::ColumnEdge(_) if self.view == crate::layout::View::Grid => Hit::Nothing,
            Hit::Header(_) if self.view == crate::layout::View::Grid => {
                crate::layout::sort_chip_at(lx, s).map_or(Hit::Nothing, Hit::Header)
            }
            other => other,
        }
    }

    pub(super) fn on_left_down(&mut self, x: f32, y: f32, double: bool, keys: usize) -> Result<()> {
        if self.settings_open {
            return self.settings_click(x, y);
        }
        if self.edit_click(x, y, double)? {
            return Ok(());
        }
        if !self.shortcuts_open {
            // A click in the other pane focuses it first; the click then acts there.
            self.focus_pane_at(x, y)?;
        }
        if self.shortcuts_open {
            self.toggle_shortcuts();
            return self.render();
        }
        if let Some(i) = self.home_hit(x, y) {
            self.open_card(i);
            return self.render();
        }
        if matches!(self.hit(x, y), Hit::Button(_) | Hit::Crumb(_)) {
            self.hot.pressed = true;
            self.dirty_toolbar = true;
        }
        let s = self.scene.scale;
        if let Some(i) = self.sidebar_hit(x, y) {
            self.press_pin(i);
        }
        if let Some(path) = self
            .sidebar_hit(x, y)
            .and_then(|i| self.side_items[i].path.clone())
        {
            self.navigate(path, true);
            return self.render();
        }
        let hit = self.hit(x, y);
        self.focus_search(hit == Hit::Search);
        match hit {
            Hit::Search => self.render(),
            Hit::Button(b) => {
                self.press(b);
                self.render()
            }
            Hit::Crumb(i) => {
                if let Some(p) = self.scene.crumb_path(i).map(str::to_owned) {
                    self.navigate(p, true);
                }
                self.render()
            }
            Hit::Header(key) => {
                self.model.set_sort(key);
                self.sel.reset(self.model.entries.len());
                self.dirty_list = true;
                self.dirty_chrome = true;
                self.render()
            }
            Hit::Scrollbar => {
                let (h, ty) = thumb_geometry(&self.vp, 32.0 * s);
                let local = y - self.scene.list_top() as f32;
                let grab = if (ty..ty + h).contains(&local) {
                    local - ty
                } else {
                    h / 2.0
                };
                self.drag_grab = Some(grab);
                // SAFETY: Capture the mouse for our window during the drag.
                unsafe { SetCapture(self.hwnd) };
                self.drag_to(local - grab);
                self.render()
            }
            Hit::List => {
                let row = self.item_at(x, y - self.scene.list_top() as f32);
                let (ctrl, shift) = (keys & MK_CONTROL != 0, keys & MK_SHIFT != 0);
                if self.press_row(x, y, row.filter(|_| !double), !ctrl && !shift) {
                    // Selected row: keep the selection so it can be dragged as a whole.
                    return Ok(());
                }
                self.change_selection(
                    |sel| match row {
                        Some(r) if shift => sel.extend_to(r, ctrl),
                        Some(r) if ctrl => sel.toggle(r),
                        Some(r) => sel.click(r),
                        None if !ctrl && !shift => sel.reset(sel_len(sel)),
                        None => {}
                    },
                    None,
                )?;
                if double && row.is_some() && !ctrl && !shift {
                    self.open_selected();
                    return self.render();
                }
                Ok(())
            }
            Hit::Address => self.start_address(),
            Hit::Tab(t) => {
                self.on_tab_hit(t)?;
                if let crate::tabstrip::TabHit::Tab(i) = t {
                    self.press_tab(i, x);
                }
                self.render()
            }
            Hit::ColumnEdge(col) => self.start_col_drag(col, double),
            Hit::SplitToggle => {
                self.toggle_split()?;
                self.render()
            }
            Hit::PreviewToggle => {
                self.toggle_preview()?;
                self.render()
            }
            Hit::ViewButton(v) => {
                self.set_view(v);
                self.render()
            }
            Hit::Nothing => Ok(()),
        }
    }
}
