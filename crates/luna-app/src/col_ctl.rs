//! Column header interaction: drag an edge to resize, double-click it to reset, right-click
//! to choose columns. Changes are saved and apply to every pane.

use super::*;
use crate::columns::{self, cfg, set_cfg, Col, ColCfg, ALL};
use luna_core::popup::{popup, Item};
use windows::Win32::UI::WindowsAndMessaging::{LoadCursorW, SetCursor, IDC_SIZEWE};

const RESET_ID: u32 = 100;

impl App {
    /// Mouse down on a column edge.
    pub(super) fn start_col_drag(&mut self, col: Col, double: bool) -> Result<()> {
        if double {
            set_cfg(cfg().with_width(col, col.default_w()));
            return self.columns_changed();
        }
        self.col_drag = Some(col);
        // SAFETY: Capture the mouse for our window during the resize.
        unsafe { SetCapture(self.hwnd) };
        show_resize_cursor();
        Ok(())
    }

    /// Mouse move while resizing. Returns `false` when no resize is in progress.
    pub(super) fn col_drag_to(&mut self, x: f32) -> Result<bool> {
        let Some(col) = self.col_drag else {
            return Ok(false);
        };
        show_resize_cursor();
        let s = self.scene.scale;
        let lx = x - self.scene.list_x() as f32;
        let c = columns::columns(self.scene.list_w() as f32, s);
        if let Some((_, right)) = c.get(col) {
            // The grip sits half a gap left of the column.
            let w = (right - lx - 5.0 * s) / s;
            let next = cfg().with_width(col, w);
            if next != cfg() {
                set_cfg(next);
                self.dirty_list = true;
                self.dirty_header = true;
                self.render()?;
            }
        }
        Ok(true)
    }

    /// Mouse up: finish a resize and save it.
    pub(super) fn end_col_drag(&mut self) -> Result<bool> {
        if self.col_drag.take().is_none() {
            return Ok(false);
        }
        // SAFETY: Releasing our own capture.
        let _ = unsafe { ReleaseCapture() };
        self.columns_changed().map(|()| true)
    }

    /// Hovering a column edge shows the resize cursor.
    pub(super) fn col_hover(&self, x: f32, y: f32) {
        if matches!(self.hit(x, y), Hit::ColumnEdge(_)) {
            show_resize_cursor();
        }
    }

    /// Right-click on the header: tick the columns to show.
    pub(super) fn column_menu(&mut self, at: POINT) -> Result<()> {
        let now = cfg();
        let mut items: Vec<Item> = vec![Item::Action {
            id: 99,
            label: crate::i18n::ts("Name"),
            checked: true,
            enabled: false,
        }];
        items.extend(
            ALL.iter().enumerate().map(|(i, &c)| {
                Item::check(i as u32 + 1, crate::i18n::ts(c.title()), now.is_shown(c))
            }),
        );
        items.push(Item::Separator);
        items.push(Item::action(RESET_ID, crate::i18n::ts("Reset columns")));
        match popup(self.hwnd, at, &items) {
            Some(RESET_ID) => set_cfg(ColCfg::default()),
            Some(id) if (1..=ALL.len() as u32).contains(&id) => {
                set_cfg(now.toggled(ALL[id as usize - 1]));
            }
            _ => return Ok(()),
        }
        self.columns_changed()
    }

    /// Settings "Reset columns".
    pub(super) fn reset_columns(&mut self) -> Result<()> {
        set_cfg(ColCfg::default());
        self.columns_changed()
    }

    /// Saves the column setup and repaints both panes.
    fn columns_changed(&mut self) -> Result<()> {
        let now = cfg();
        if let Err(e) = self.prefs.update(|s| now.store(s)) {
            self.flash = Some(format!("Couldn't save settings: {}", e.message()));
        }
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.render()?;
        self.refresh_other_pane()
    }
}

fn show_resize_cursor() {
    // SAFETY: Loads a shared system cursor and makes it current for this thread's window.
    unsafe {
        if let Ok(c) = LoadCursorW(None, IDC_SIZEWE) {
            SetCursor(Some(c));
        }
    }
}
