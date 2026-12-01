//! View mode (Details/Grid) geometry, theme application, Home data and folder summary.

use super::*;

impl App {
    /// Title and "size, files, folders" line for the current folder.
    pub(super) fn summary(&self) -> paint::Summary {
        let title = if self.is_recycle() {
            crate::i18n::ts("Recycle Bin").to_owned()
        } else if self.scene.split {
            self.model.path.clone()
        } else {
            path::segments(&self.model.path)
                .last()
                .map(|(l, _)| l.clone())
                .unwrap_or_default()
        };
        let (mut files, mut folders, mut bytes) = (0usize, 0usize, 0u64);
        for e in &self.model.entries {
            if e.is_dir {
                folders += 1;
            } else {
                files += 1;
                bytes += e.size;
            }
        }
        let stats = crate::i18n::stats(&luna_core::format::bytes(bytes), files, folders);
        paint::Summary {
            title,
            stats,
            grid: self.view == crate::layout::View::Grid && !self.is_recycle(),
            recycle: self.is_recycle(),
            focused: self.scene.split && self.header_focus,
        }
    }

    pub(super) fn start_animation(&mut self) {
        if !self.vp.is_animating() {
            self.last_tick = None;
        }
    }

    pub(super) fn is_home(&self) -> bool {
        self.model.path == HOME
    }
}

/// Number of rows a selection is sized for (used to clear while keeping capacity).
pub(super) fn sel_len(sel: &Selection) -> usize {
    sel.capacity()
}

impl App {
    /// Re-applies colours after a theme change: title bar, every surface and all rows.
    pub(super) fn apply_theme(&mut self) {
        luna_ui::host::set_dark_titlebar(self.hwnd, palette::is_dark());
        self.scene.force_thumb_repaint();
        self.dirty_list = true;
        self.dirty_chrome = true;
    }
}

/// Local hour 0..=23 for the Home greeting.
pub(super) fn local_hour() -> u16 {
    // SAFETY: Returns the current local time by value.
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }.wHour
}

impl App {
    /// Loads recent files on a COM worker thread; the result arrives as `WM_RECENT`.
    pub(super) fn load_recent(&self) {
        let tx = self.recent_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: This worker owns its COM apartment for the shell-link reads.
            let _ = unsafe {
                windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                )
            };
            // A closed receiver only means the window is gone.
            let _ = tx.send(luna_core::recent::recent_items(24));
            // SAFETY: Posting to our window from a worker thread.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_RECENT,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }

    /// Opens a Home card: folders navigate, files launch with their default app.
    pub(super) fn open_card(&mut self, i: usize) {
        let Some(card) = self.home_cards.get(i).cloned() else {
            return;
        };
        if let home::CardKind::Recent { is_dir: false } = card.kind {
            let wide = path::to_wide_z(&card.path);
            // SAFETY: `wide` is NUL-terminated; ShellExecute launches the default handler.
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
            return;
        }
        self.navigate(card.path, true);
    }
}

impl App {
    pub(super) fn grid(&self) -> GridGeom {
        GridGeom::new(self.scene.list_w() as f32, self.scene.scale)
    }

    pub(super) fn row_height(&self) -> f32 {
        if self.is_recycle() || self.view == crate::layout::View::Details {
            (ROW_DIP * self.scene.scale).round()
        } else {
            self.grid().tile_h
        }
    }

    /// Number of virtual rows: one per entry, or one per line of tiles.
    pub(super) fn virtual_rows(&self) -> usize {
        let n = self.model.entries.len();
        if self.is_recycle() || self.view == crate::layout::View::Details {
            n
        } else {
            self.grid().rows(n)
        }
    }

    /// Virtual row containing entry `i`.
    pub(super) fn row_of(&self, i: usize) -> usize {
        if self.is_recycle() || self.view == crate::layout::View::Details {
            i
        } else {
            i / self.grid().cols.max(1)
        }
    }

    /// Entry under window x and list-relative y.
    pub(super) fn item_at(&self, x: f32, list_y: f32) -> Option<usize> {
        let row = self.vp.row_at(list_y)?;
        if self.is_recycle() || self.view == crate::layout::View::Details {
            Some(row)
        } else {
            let lx = x - self.scene.list_x() as f32;
            self.grid().item_at(row, lx, self.model.entries.len())
        }
    }

    /// Switches Details/Grid keeping the focused (or first visible) entry in view.
    pub(super) fn set_view(&mut self, view: crate::layout::View) {
        if view == self.view {
            return;
        }
        let anchor = self.sel.focus.unwrap_or_else(|| match self.view {
            crate::layout::View::Details => (self.vp.offset / self.vp.row_h.max(1.0)) as usize,
            crate::layout::View::Grid => {
                (self.vp.offset / self.vp.row_h.max(1.0)) as usize * self.grid().cols
            }
        });
        self.view = view;
        self.vp.row_h = self.row_height();
        self.vp.count = self.virtual_rows();
        self.vp.jump_to(self.row_of(anchor) as f32 * self.vp.row_h);
        self.dirty_list = true;
        self.dirty_status = true;
        self.dirty_header = true;
    }

    pub(super) fn paint_status(&mut self) -> Result<()> {
        let text = self.status();
        self.scene.paint_status(
            &self.gpu,
            &self.fonts,
            &paint::StatusBar {
                text: &text,
                view: self.view,
                hot: self.status_hot,
                preview_open: self.scene.preview_open,
                preview_hot: self.preview_hot,
                split_open: self.scene.split,
                split_hot: self.split_hot,
            },
        )
    }

    /// Repaints rows `rows` (hover, drop highlight) with the current style.
    pub(super) fn repaint_rows(&mut self, rows: &[usize]) -> Result<()> {
        let style = row_style(
            &self.sel,
            self.view,
            self.grid(),
            self.vp.row_h,
            self.scene.list_w(),
            self.hover,
            self.drag.drop_row,
            self.edit.rename_view(),
            &self.model.path,
            (self.model.path == crate::recycle::RECYCLE_BIN)
                .then_some(self.recycle.visible.as_slice()),
        );
        self.scene
            .repaint_rows(&self.fonts, &self.icons, &self.model.entries, rows, &style)
    }
}

// Plain field-by-field constructor that keeps borrows of `App` disjoint.
#[allow(clippy::too_many_arguments)]
/// Row painting style borrowing only the selection (keeps other `App` fields free to mutate).
pub(super) fn row_style<'a>(
    sel: &'a Selection,
    view: crate::layout::View,
    grid: GridGeom,
    row_h: f32,
    list_w: u32,
    hover: Option<usize>,
    drop: Option<usize>,
    edit: Option<(usize, &'a crate::textfield::FieldView)>,
    dir: &'a str,
    recycle: Option<&'a [luna_core::recycle::RecycleItem]>,
) -> RowStyle<'a> {
    RowStyle {
        view: if recycle.is_some() {
            crate::layout::View::Details
        } else {
            view
        },
        grid,
        row_h,
        width: list_w as f32,
        dir,
        selection: sel,
        hover,
        drop,
        edit,
        recycle,
    }
}
