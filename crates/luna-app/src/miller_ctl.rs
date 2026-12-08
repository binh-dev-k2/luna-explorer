//! Controller for Miller columns (`View::Columns`): manages stacked `DirModel` columns,
//! keyboard Left/Right/Up/Down navigation, mouse click/wheel, and inline preview syncing.

use super::*;
use crate::layout::row_height_px;
use crate::miller::{col_width, ensure_col_visible, preview_width};

pub(super) const WM_MILLER: u32 = super::WM_APP + 17;

pub(super) struct MillerCol {
    pub model: DirModel,
    pub selected: Option<usize>,
    pub scroll: f32,
    pub pending_select_name: Option<String>,
}

impl MillerCol {
    fn open(path: String, select_name: Option<String>, hwnd: HWND) -> Self {
        let mut model = DirModel::new();
        let raw = hwnd.0 as usize;
        model.open(path, move || {
            // SAFETY: Posting wakeup to our main window from listing worker thread.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(raw as *mut c_void)),
                    WM_MILLER,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
        Self {
            model,
            selected: None,
            scroll: 0.0,
            pending_select_name: select_name,
        }
    }

    fn sync_pending(&mut self, list_h: f32, row_h: f32) {
        if self.model.is_busy() {
            return;
        }
        if let Some(name) = self.pending_select_name.take() {
            self.selected = self
                .model
                .entries
                .iter()
                .position(|e| e.name.eq_ignore_ascii_case(&name));
            if let Some(idx) = self.selected {
                if list_h > 0.0 && row_h > 0.0 {
                    let max_s = (self.model.entries.len() as f32 * row_h - list_h).max(0.0);
                    let ideal = idx as f32 * row_h - (list_h - row_h) * 0.5;
                    self.scroll = ideal.clamp(0.0, max_s);
                }
            }
        } else if self.selected.is_none() && !self.model.entries.is_empty() {
            self.selected = Some(0);
        }
    }
}

pub(super) struct MillerState {
    pub cols: Vec<MillerCol>,
    pub active: usize,
    pub h_scroll: f32,
    pub hover: Option<(usize, usize)>,
    pub show_preview: bool,
    pub scroll_dirty: bool,
    pub dirty_col: Option<usize>,
}

impl Default for MillerState {
    fn default() -> Self {
        Self {
            cols: Vec::new(),
            active: 0,
            h_scroll: 0.0,
            hover: None,
            show_preview: true,
            scroll_dirty: false,
            dirty_col: None,
        }
    }
}

impl MillerState {
    pub fn clear(&mut self) {
        self.cols.clear();
        self.active = 0;
        self.h_scroll = 0.0;
        self.hover = None;
        self.scroll_dirty = false;
        self.dirty_col = None;
    }

    pub fn active_col(&self) -> Option<&MillerCol> {
        self.cols.get(self.active)
    }

    pub fn column_paths(&self) -> Vec<String> {
        self.cols.iter().map(|c| c.model.path.clone()).collect()
    }
}

impl App {
    pub(super) fn is_columns_view(&self) -> bool {
        self.view == crate::layout::View::Columns
            && !self.is_home()
            && !self.is_recycle()
            && !self.is_tag_view()
    }

    pub(super) fn sync_miller_to_current(&mut self) {
        if !self.is_columns_view() {
            self.view2.miller.clear();
            return;
        }
        let cur = self.model.path.clone();
        if cur.is_empty() {
            return;
        }
        let mut cols = Vec::new();
        if let Some(parent) = path::parent(&cur) {
            let child = path::segments(&cur).last().map(|(l, _)| l.clone());
            cols.push(MillerCol::open(parent, child, self.hwnd));
        }
        let cur_sel = self
            .sel
            .single()
            .or(self.sel.focus)
            .and_then(|i| self.model.entries.get(i))
            .map(|e| e.name.clone());
        cols.push(MillerCol::open(cur, cur_sel, self.hwnd));
        self.view2.miller.active = cols.len() - 1;
        self.view2.miller.cols = cols;
        self.view2.miller.hover = None;
        self.scroll_miller_visible();
    }

    pub(super) fn restore_miller_columns(&mut self, paths: &[String]) {
        if !self.is_columns_view() || paths.is_empty() {
            return;
        }
        let mut cols = Vec::with_capacity(paths.len());
        for (i, p) in paths.iter().enumerate() {
            let next_child = paths
                .get(i + 1)
                .and_then(|next| path::segments(next).last().map(|(l, _)| l.clone()));
            cols.push(MillerCol::open(p.clone(), next_child, self.hwnd));
        }
        self.view2.miller.active = cols.len().saturating_sub(1);
        self.view2.miller.cols = cols;
        self.view2.miller.hover = None;
        self.scroll_miller_visible();
    }

    pub(super) fn on_miller_listing(&mut self) -> Result<()> {
        if !self.is_columns_view() {
            return Ok(());
        }
        let mut changed = false;
        let list_h = self.scene.list_height();
        let row_h = row_height_px(crate::display::opts().density, self.scene.scale);
        for col in &mut self.view2.miller.cols {
            let busy_before = col.model.is_busy();
            if col.model.drain() {
                changed = true;
                if busy_before && !col.model.is_busy() {
                    col.sync_pending(list_h, row_h);
                }
            }
        }
        if !changed {
            return Ok(());
        }
        self.open_child_column_if_dir();
        self.scroll_miller_visible();
        self.update_preview();
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    pub(super) fn open_child_column_if_dir(&mut self) {
        let m = &mut self.view2.miller;
        let Some(act) = m.cols.get(m.active) else {
            return;
        };
        let Some(sel_i) = act.selected else { return };
        let Some(entry) = act.model.entries.get(sel_i) else {
            return;
        };
        if !entry.is_dir {
            m.cols.truncate(m.active + 1);
            return;
        }
        let next_path = path::join(&act.model.path, &entry.name);
        let already = m
            .cols
            .get(m.active + 1)
            .is_some_and(|c| c.model.path.eq_ignore_ascii_case(&next_path));
        if !already {
            m.cols.truncate(m.active + 1);
            m.cols.push(MillerCol::open(next_path, None, self.hwnd));
        }
    }

    pub(super) fn scroll_miller_visible(&mut self) {
        let s = self.scene.scale;
        let list_w = self.scene.list_w() as f32;
        let col_w = col_width(
            self.view2.miller.cols.len(),
            list_w,
            s,
            self.view2.miller.show_preview,
        );
        let pw = preview_width(
            self.view2.miller.cols.len(),
            col_w,
            list_w,
            s,
            self.view2.miller.show_preview,
        );
        self.view2.miller.h_scroll = ensure_col_visible(
            self.view2.miller.active,
            self.view2.miller.cols.len(),
            col_w,
            pw,
            list_w,
            self.view2.miller.h_scroll,
        );
    }

    pub(super) fn select_in_active_col(&mut self, next: usize) {
        let list_h = self.scene.list_height();
        let row_h = row_height_px(crate::display::opts().density, self.scene.scale);
        let Some(col) = self.view2.miller.cols.get_mut(self.view2.miller.active) else {
            return;
        };
        if col.model.entries.is_empty() {
            return;
        }
        let clamped = next.min(col.model.entries.len() - 1);
        col.selected = Some(clamped);
        let top = clamped as f32 * row_h;
        let max_s = (col.model.entries.len() as f32 * row_h - list_h).max(0.0);
        if top < col.scroll {
            col.scroll = top;
        } else if top + row_h > col.scroll + list_h {
            col.scroll = (top + row_h - list_h).clamp(0.0, max_s);
        }
        self.open_child_column_if_dir();
        self.scroll_miller_visible();
        self.update_preview();
        self.dirty_list = true;
    }

    pub(super) fn miller_key(&mut self, vk: VIRTUAL_KEY) -> Result<bool> {
        if !self.is_columns_view() {
            return Ok(false);
        }
        let m = &mut self.view2.miller;
        let Some(col) = m.cols.get(m.active) else {
            return Ok(false);
        };
        let n = col.model.entries.len();
        let cur = col.selected;
        match vk {
            VK_LEFT => {
                if m.active > 0 {
                    m.active -= 1;
                    m.cols.truncate(m.active + 2);
                } else if let Some(first) = m.cols.first() {
                    if let Some(parent) = path::parent(&first.model.path) {
                        let child = path::segments(&first.model.path)
                            .last()
                            .map(|(l, _)| l.clone());
                        m.cols.insert(0, MillerCol::open(parent, child, self.hwnd));
                        m.active = 0;
                    }
                }
                self.sync_active_dir_from_miller();
                self.scroll_miller_visible();
                self.update_preview();
                self.dirty_list = true;
                self.dirty_chrome = true;
                self.request_frame_ok().map(|()| true)
            }
            VK_RIGHT | VK_RETURN => {
                let target = cur.and_then(|i| col.model.entries.get(i)).cloned();
                let dir = col.model.path.clone();
                if let Some(e) = target {
                    if e.is_dir && m.active + 1 < m.cols.len() {
                        m.active += 1;
                        if m.cols[m.active].selected.is_none()
                            && !m.cols[m.active].model.entries.is_empty()
                        {
                            m.cols[m.active].selected = Some(0);
                        }
                        self.open_child_column_if_dir();
                        self.sync_active_dir_from_miller();
                        self.scroll_miller_visible();
                        self.update_preview();
                        self.dirty_list = true;
                        self.dirty_chrome = true;
                        return self.request_frame_ok().map(|()| true);
                    } else if vk == VK_RETURN && !e.is_dir {
                        let wide = path::to_wide_z(&path::join(&dir, &e.name));
                        // SAFETY: Launches file's registered shell handler on UI thread.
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
                        return Ok(true);
                    }
                }
                Ok(true)
            }
            VK_DOWN if n > 0 => {
                self.select_in_active_col(cur.map_or(0, |c| (c + 1).min(n - 1)));
                self.request_frame_ok().map(|()| true)
            }
            VK_UP if n > 0 => {
                self.select_in_active_col(cur.map_or(0, |c| c.saturating_sub(1)));
                self.request_frame_ok().map(|()| true)
            }
            VK_HOME if n > 0 => {
                self.select_in_active_col(0);
                self.request_frame_ok().map(|()| true)
            }
            VK_END if n > 0 => {
                self.select_in_active_col(n - 1);
                self.request_frame_ok().map(|()| true)
            }
            _ => Ok(false),
        }
    }

    pub(super) fn reveal_in_active_miller_col(&mut self, name: &str) {
        let m = &mut self.view2.miller;
        let Some(col) = m.cols.get_mut(m.active) else {
            return;
        };
        if col.model.is_busy() {
            col.pending_select_name = Some(name.to_owned());
            return;
        }
        let Some(idx) = col
            .model
            .entries
            .iter()
            .position(|e| e.name.eq_ignore_ascii_case(name))
        else {
            col.pending_select_name = Some(name.to_owned());
            return;
        };
        self.select_in_active_col(idx);
        let list_h = self.scene.list_height();
        let row_h = row_height_px(crate::display::opts().density, self.scene.scale);
        if let Some(c) = self.view2.miller.cols.get_mut(self.view2.miller.active) {
            if list_h > 0.0 && row_h > 0.0 {
                let max_s = (c.model.entries.len() as f32 * row_h - list_h).max(0.0);
                c.scroll = (idx as f32 * row_h - (list_h - row_h) * 0.5).clamp(0.0, max_s);
            }
        }
    }

    pub(super) fn sync_active_dir_from_miller(&mut self) {
        if let Some(col) = self.view2.miller.active_col() {
            if !col.model.path.is_empty() {
                self.model.path = col.model.path.clone();
                self.dirty_toolbar = true;
                self.dirty_header = true;
            }
        }
    }
}
