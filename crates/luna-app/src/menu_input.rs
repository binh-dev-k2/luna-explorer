//! Right button and context-menu (mouse or keyboard) handling.

use super::*;

impl App {
    /// Right button down: Explorer keeps a multi-selection when the row is already selected,
    /// otherwise selects just that row (or clears on empty space).
    pub(super) fn on_right_down(&mut self, x: f32, y: f32) -> Result<()> {
        if self.confirm_open() {
            return Ok(());
        }
        self.dismiss_menu()?;
        self.focus_pane_at(x, y)?;
        if !matches!(self.hit(x, y), Hit::List) {
            return Ok(());
        }
        let row = self.item_at(x, y - self.scene.list_top() as f32);
        match row {
            Some(r) if self.sel.contains(r) => Ok(()),
            Some(r) => self.change_selection(|s| s.click(r), None),
            None => self.change_selection(|s| s.reset(sel_len(s)), None),
        }
    }

    /// `WM_CONTEXTMENU`: mouse (screen coordinates) or keyboard (Shift+F10 / Menu key, -1).
    pub(super) fn on_context_menu(&mut self, lparam: LPARAM) -> Result<bool> {
        if self.confirm_open() {
            return Ok(true);
        }
        // SAFETY: Reading the keyboard state of this thread.
        let extended = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
        let keyboard = lparam.0 as i32 == -1;
        let (at, on_items) = if keyboard {
            let row = self.sel.focus.unwrap_or(0);
            let y = self.scene.list_top() as f32
                + self.row_of(row).unwrap_or(0) as f32 * self.vp.row_h
                - self.vp.offset
                + self.vp.row_h;
            let mut pt = POINT {
                x: (self.scene.list_x() as f32 + 48.0 * self.scene.scale) as i32,
                y: y as i32,
            };
            // SAFETY: Converting a client point of our own window.
            let _ = unsafe { ClientToScreen(self.hwnd, &raw mut pt) };
            (pt, self.sel.count() > 0 || self.sel.focus.is_some())
        } else {
            let (sx, sy) = mouse_point(lparam);
            let screen = POINT {
                x: sx as i32,
                y: sy as i32,
            };
            let mut client = screen;
            // SAFETY: Converting a screen point relative to our own window.
            let _ = unsafe { ScreenToClient(self.hwnd, &raw mut client) };
            let (cx, cy) = (client.x as f32, client.y as f32);
            if let Some(sidebar::SideHit::Item(i)) = self.sidebar_hit(cx, cy) {
                self.sidebar_menu(i, screen)?;
                return Ok(true);
            }
            if let Some(sidebar::SideHit::Section(sec)) = self.sidebar_hit(cx, cy) {
                match sec {
                    sidebar::Section::Tags => {
                        self.tags_section_menu(screen)?;
                        return Ok(true);
                    }
                    sidebar::Section::QuickAccess => {
                        self.quick_access_menu(screen)?;
                        return Ok(true);
                    }
                    _ => {}
                }
            }
            if self.launcher_open() {
                if let Some(l) = &self.launcher {
                    if let Ok(Some(idx)) = crate::launcher::hit(
                        self.scene.width as f32,
                        self.scene.scale,
                        l.results.len(),
                        cx,
                        cy,
                    ) {
                        if let Some(&item_idx) = l.results.get(idx) {
                            let path = l.items[item_idx].path.clone();
                            self.launcher_item_menu(path, screen)?;
                            return Ok(true);
                        }
                    }
                }
            }
            if self.is_home() {
                if let Some(ci) = self.home_hit(cx, cy) {
                    if let Some(card) = self.home_cards.get(ci).cloned() {
                        if let crate::home::CardKind::Drive(kind) = card.kind {
                            self.drive_menu(card.path, kind, screen)?;
                            return Ok(true);
                        }
                    }
                }
            }
            match self.hit(cx, cy) {
                Hit::List => {}
                Hit::Header(_) | Hit::ColumnEdge(_)
                    if self.view == crate::layout::View::Details
                        && !self.is_home()
                        && !self.is_recycle() =>
                {
                    self.focus_pane_at(cx, cy)?;
                    self.column_menu(screen)?;
                    return Ok(true);
                }
                _ => return Ok(false),
            }
            let row = self.item_at(
                client.x as f32,
                client.y as f32 - self.scene.list_top() as f32,
            );
            (screen, row.is_some_and(|r| self.sel.contains(r)))
        };
        if extended && !self.is_recycle() && crate::display::opts().shell_extensions {
            self.context_menu(at, on_items, true);
            return self.request_frame_ok().map(|()| true);
        }
        self.open_menu(at, on_items).map(|()| true)
    }
}
