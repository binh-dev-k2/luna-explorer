//! Mouse and wheel input handling for Miller columns (`View::Columns`).

use super::*;
use crate::layout::row_height_px;
use crate::miller::{hit_at, COL_W_DIP};

impl App {
    pub(super) fn miller_click(&mut self, x: f32, y: f32, double: bool) -> Result<bool> {
        if !self.is_columns_view() {
            return Ok(false);
        }
        let s = self.scene.scale;
        let lx = x - self.scene.list_x() as f32;
        let ly = y - self.scene.list_top() as f32;
        let col_w = (COL_W_DIP * s).round();
        let row_h = row_height_px(crate::display::opts().density, s);
        let cols: Vec<(f32, usize)> = self
            .view2
            .miller
            .cols
            .iter()
            .map(|c| (c.scroll, c.model.entries.len()))
            .collect();
        let Some((ci, row)) = hit_at(lx, ly, self.view2.miller.h_scroll, col_w, row_h, &cols)
        else {
            return Ok(true);
        };
        self.view2.miller.active = ci;
        if let Some(ri) = row {
            self.view2.miller.cols[ci].selected = Some(ri);
            self.open_child_column_if_dir();
            if double {
                let e = &self.view2.miller.cols[ci].model.entries[ri];
                if !e.is_dir {
                    let full = path::join(&self.view2.miller.cols[ci].model.path, &e.name);
                    let wide = path::to_wide_z(&full);
                    // SAFETY: Launches file's shell open verb.
                    unsafe {
                        ShellExecuteW(
                            Some(self.hwnd),
                            w!("open"),
                            PCWSTR(wide.as_ptr()),
                            None,
                            None,
                            SW_SHOWNORMAL,
                        )
                    };
                }
            }
        }
        self.sync_active_dir_from_miller();
        self.scroll_miller_visible();
        self.update_preview();
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.render().map(|()| true)
    }

    pub(super) fn miller_hover(&mut self, x: f32, y: f32) -> Result<bool> {
        if !self.is_columns_view() {
            return Ok(false);
        }
        let s = self.scene.scale;
        let lx = x - self.scene.list_x() as f32;
        let ly = y - self.scene.list_top() as f32;
        let col_w = (COL_W_DIP * s).round();
        let row_h = row_height_px(crate::display::opts().density, s);
        let cols: Vec<(f32, usize)> = self
            .view2
            .miller
            .cols
            .iter()
            .map(|c| (c.scroll, c.model.entries.len()))
            .collect();
        let hit = hit_at(lx, ly, self.view2.miller.h_scroll, col_w, row_h, &cols)
            .and_then(|(c, r)| r.map(|ri| (c, ri)));
        if hit != self.view2.miller.hover {
            self.view2.miller.hover = hit;
            self.dirty_list = true;
            self.render()?;
        }
        Ok(true)
    }

    pub(super) fn miller_wheel(&mut self, lx: f32, delta: i16) -> Result<bool> {
        if !self.is_columns_view() {
            return Ok(false);
        }
        let s = self.scene.scale;
        let col_w = (COL_W_DIP * s).round();
        let row_h = row_height_px(crate::display::opts().density, s);
        let ci = ((lx + self.view2.miller.h_scroll) / col_w.max(1.0)) as usize;
        let list_h = self.scene.list_height();
        if let Some(col) = self.view2.miller.cols.get_mut(ci) {
            let max_s = (col.model.entries.len() as f32 * row_h - list_h).max(0.0);
            col.scroll = (col.scroll - f32::from(delta) / 120.0 * 3.0 * row_h).clamp(0.0, max_s);
            self.dirty_list = true;
            self.render()?;
        }
        Ok(true)
    }
}
