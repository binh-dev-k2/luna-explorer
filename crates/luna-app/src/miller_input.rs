//! Mouse and wheel input handling for Miller columns (`View::Columns`).

use super::*;
use crate::layout::row_height_px;
use crate::miller::{col_bounds, col_width, hit_at, ColView};
use crate::model::LoadState;
use crate::preview_pane::PaneInfo;

impl App {
    fn miller_col_w(&self) -> f32 {
        col_width(
            self.view2.miller.cols.len(),
            self.scene.list_w() as f32,
            self.scene.scale,
            self.view2.miller.show_preview,
        )
    }

    pub(super) fn miller_preview_close_hit(&self, x: f32, y: f32) -> bool {
        if !self.is_columns_view() || !self.view2.miller.show_preview {
            return false;
        }
        let s = self.scene.scale;
        let lx = x - self.scene.list_x() as f32;
        let ly = y - self.scene.list_top() as f32;
        let list_w = self.scene.list_w() as f32;
        let list_h = self.scene.list_height();
        if lx < 0.0 || lx >= list_w || ly < 0.0 || ly >= list_h {
            return false;
        }
        let col_w = self.miller_col_w();
        let col_count = self.view2.miller.cols.len();
        let px = col_count as f32 * col_w - self.view2.miller.h_scroll;
        if lx < px {
            return false;
        }
        let pw = crate::miller::preview_width(col_count, col_w, list_w, s, true);
        let pane_w = pw.min((list_w - px).max(0.0));
        crate::preview_pane::close_hit(lx - px, ly, pane_w, s)
    }

    pub(super) fn miller_click(&mut self, x: f32, y: f32, double: bool) -> Result<bool> {
        if !self.is_columns_view() {
            return Ok(false);
        }
        if self.miller_preview_close_hit(x, y) {
            self.close_preview()?;
            return self.request_frame_ok().map(|()| true);
        }
        let s = self.scene.scale;
        let lx = x - self.scene.list_x() as f32;
        let ly = y - self.scene.list_top() as f32;
        let col_w = self.miller_col_w();
        let row_h = row_height_px(crate::display::opts().density, s);
        let col_count = self.view2.miller.cols.len();
        if self.view2.miller.show_preview {
            let px = col_count as f32 * col_w - self.view2.miller.h_scroll;
            if lx >= px && lx < self.scene.list_w() as f32 && ly >= 0.0 {
                return Ok(true);
            }
        }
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
        self.request_frame_ok().map(|()| true)
    }

    pub(super) fn miller_hover(&mut self, x: f32, y: f32) -> Result<bool> {
        if !self.is_columns_view() {
            return Ok(false);
        }
        let close_hot = self.miller_preview_close_hit(x, y);
        let s = self.scene.scale;
        let lx = x - self.scene.list_x() as f32;
        let ly = y - self.scene.list_top() as f32;
        let col_w = self.miller_col_w();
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
        if hit != self.view2.miller.hover || close_hot != self.preview_close_hot {
            self.view2.miller.hover = hit;
            self.preview_close_hot = close_hot;
            self.dirty_list = true;
            self.request_frame();
        }
        Ok(true)
    }

    pub(super) fn miller_wheel(&mut self, lx: f32, delta: i16) -> Result<bool> {
        if !self.is_columns_view() {
            return Ok(false);
        }
        let s = self.scene.scale;
        let col_w = self.miller_col_w();
        let row_h = row_height_px(crate::display::opts().density, s);
        let ci = ((lx + self.view2.miller.h_scroll) / col_w.max(1.0)) as usize;
        let list_h = self.scene.list_height();
        if let Some(col) = self.view2.miller.cols.get_mut(ci) {
            let max_s = (col.model.entries.len() as f32 * row_h - list_h).max(0.0);
            let next = (col.scroll - f32::from(delta) / 120.0 * 3.0 * row_h).clamp(0.0, max_s);
            if (next - col.scroll).abs() >= 0.5 {
                col.scroll = next;
                let m = &mut self.view2.miller;
                m.dirty_col = if m.scroll_dirty && m.dirty_col != Some(ci) {
                    None
                } else if !m.scroll_dirty {
                    Some(ci)
                } else {
                    m.dirty_col
                };
                m.scroll_dirty = true;
            }
        }
        Ok(true)
    }

    pub(super) fn paint_miller_list(&mut self, only_col: Option<usize>) -> Result<()> {
        let entry = self.miller_preview_target().map(|(e, _)| e);
        let preview = self.preview.clone();
        let is_network = self.view2.miller.active_col().is_some_and(|c| {
            c.model
                .path
                .eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL)
        });
        let mut ui = std::mem::take(&mut self.preview_ui);
        let player = self.media_player.as_ref();
        let mut info = PaneInfo {
            entry: entry.as_ref(),
            preview: &preview,
            is_network,
            close_hot: self.preview_close_hot,
            ui: &mut ui,
            player,
        };
        let only_col = only_col.filter(|_| self.scene.custom_surface_ready());
        let show_preview = self.view2.miller.show_preview;
        let m = &self.view2.miller;
        let col_views: Vec<ColView<'_>> = m
            .cols
            .iter()
            .enumerate()
            .map(|(i, c)| ColView {
                entries: &c.model.entries,
                selected: c.selected,
                scroll: c.scroll,
                active: i == m.active,
                hover: m.hover.and_then(|(hc, hr)| (hc == i).then_some(hr)),
                loading: c.model.state == LoadState::Loading,
                is_network: c
                    .model
                    .path
                    .eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL),
            })
            .collect();
        let h_scroll = m.h_scroll;
        let dirty_x = only_col.map(|ci| {
            col_bounds(
                ci,
                col_views.len(),
                self.scene.list_w() as f32,
                self.scene.scale,
                h_scroll,
                show_preview,
            )
        });
        let icons = &self.icons;
        let res = {
            let pane = show_preview.then_some(&mut info);
            self.scene
                .paint_custom_list(&self.fonts, dirty_x, |p, w, h| {
                    crate::miller::paint(p, icons, &col_views, h_scroll, pane, only_col, (w, h));
                })
        };
        self.preview_ui = ui;
        res
    }

    pub(super) fn miller_preview_target(&self) -> Option<(luna_core::FileEntry, String)> {
        let col = self.view2.miller.active_col()?;
        let i = col.selected?;
        let e = col.model.entries.get(i)?.clone();
        let full = path::join(&col.model.path, &e.name);
        Some((e, full))
    }
}
