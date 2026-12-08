//! Column header interaction: drag an edge to resize, double-click it to reset, right-click
//! to choose columns. Changes are saved and apply to every pane.

use super::ctxmenu_ctl::CustomAction;
use super::*;
use crate::columns::{self, cfg, set_cfg, Col, ColCfg, ALL};
use crate::popup_menu::{CustomEntry, CustomItem};
use windows::Win32::UI::WindowsAndMessaging::{LoadCursorW, SetCursor, IDC_SIZEWE};

const RESET_ID: u32 = 100;
const FIT_ALL_ID: u32 = 101;

impl App {
    /// Mouse down on a column edge: drag to resize, or double-click to auto-fit column contents.
    pub(super) fn start_col_drag(&mut self, col: Col, double: bool) -> Result<()> {
        if double {
            let w = self.measure_fit_col_width(col);
            set_cfg(cfg().with_width(col, w));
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
                self.request_frame();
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
        let mut items: Vec<CustomEntry> = vec![Some(
            CustomItem::check(99, "Name", true).with_enabled(false),
        )];
        items.extend(
            ALL.iter()
                .enumerate()
                .map(|(i, &c)| Some(CustomItem::check(i as u32 + 1, c.title(), now.is_shown(c)))),
        );
        items.push(None);
        items.push(Some(CustomItem::action(
            FIT_ALL_ID,
            "Size all columns to fit",
            "\u{E9A6}",
        )));
        items.push(Some(CustomItem::action(
            RESET_ID,
            "Reset columns",
            "\u{E72C}",
        )));
        self.open_custom_menu(at, items, CustomAction::Columns)
    }

    pub(super) fn on_column_menu(&mut self, id: u32) -> Result<()> {
        match id {
            FIT_ALL_ID => self.fit_all_columns(),
            RESET_ID => set_cfg(ColCfg::default()),
            id if (1..=ALL.len() as u32).contains(&id) => {
                set_cfg(cfg().toggled(ALL[id as usize - 1]));
            }
            _ => return Ok(()),
        }
        self.columns_changed()
    }

    fn fit_all_columns(&self) {
        let mut next = cfg();
        for &c in &ALL {
            if next.is_shown(c) {
                next = next.with_width(c, self.measure_fit_col_width(c));
            }
        }
        set_cfg(next);
    }

    fn measure_fit_col_width(&self, col: Col) -> f32 {
        let s = self.scene.scale.max(1.0);
        let mut max_dip = luna_ui::measure(
            &self.gpu.dwrite,
            &self.fonts.header,
            crate::i18n::ts(col.title()),
        )
        .unwrap_or(60.0)
            / s;
        let sample_limit = self.model.entries.len().min(400);
        for e in &self.model.entries[..sample_limit] {
            let txt = if col == Col::Tags {
                let n = self
                    .view2
                    .tags
                    .entry_tags
                    .get(&e.name.to_lowercase())
                    .map_or(0, Vec::len);
                if n > 0 {
                    "MMMM".to_owned()
                } else {
                    String::new()
                }
            } else {
                col.value(e)
            };
            if !txt.is_empty() {
                let w =
                    luna_ui::measure(&self.gpu.dwrite, &self.fonts.body, &txt).unwrap_or(0.0) / s;
                if w > max_dip {
                    max_dip = w;
                }
            }
        }
        (max_dip + 22.0).clamp(columns::MIN_W_DIP, columns::MAX_W_DIP)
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
        self.request_frame();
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
