//! View mode (Details/Grid/Columns) geometry, theme application, Home data and folder stats.

use super::*;

impl App {
    /// Header mode flags for the current view and split-pane focus indicator.
    pub(super) fn summary(&self) -> paint::Summary {
        paint::Summary {
            grid: self.view == crate::layout::View::Grid && !self.is_recycle(),
            columns_view: self.is_columns_view(),
            recycle: self.is_recycle(),
            focused: self.scene.split && self.header_focus,
        }
    }

    /// Formatted "size • files • folders" breakdown for the footer status bar.
    pub(super) fn folder_stats(&self) -> String {
        let (mut files, mut folders, mut bytes) = (0usize, 0usize, 0u64);
        for e in &self.model.entries {
            if e.is_dir {
                folders += 1;
            } else {
                files += 1;
                bytes += e.size;
            }
        }
        crate::i18n::stats(&luna_core::format::bytes(bytes), files, folders)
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
    /// Re-applies colours after a theme or visual-effects change: title bar, backdrop, surfaces.
    pub(super) fn apply_theme(&mut self) {
        luna_ui::host::set_dark_titlebar(self.hwnd, palette::is_dark());
        luna_ui::host::set_backdrop_enabled(self.hwnd, palette::effects());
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

    pub(super) fn open_default_file(&self, file_path: &str) {
        let wide = path::to_wide_z(file_path);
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
    }

    /// Opens a Home card: folders navigate, files launch with their default app.
    pub(super) fn open_card(&mut self, i: usize) {
        let Some(card) = self.home_cards.get(i).cloned() else {
            return;
        };
        if card.missing {
            self.flash = Some(crate::i18n::ts("Item no longer exists").to_owned());
            self.dirty_status = true;
            return;
        }
        if matches!(
            card.kind,
            home::CardKind::Recent { is_dir: false } | home::CardKind::Favorite { is_dir: false }
        ) {
            self.open_default_file(&card.path);
            return;
        }
        self.navigate(card.path, true);
    }
}

impl App {
    pub(super) fn grid(&self) -> GridGeom {
        GridGeom::new(
            self.scene.list_w() as f32,
            self.scene.scale,
            crate::display::opts().thumb_size,
        )
    }

    pub(super) fn row_height(&self) -> f32 {
        if self.is_recycle() || self.view != crate::layout::View::Grid {
            row_height_px(crate::display::opts().density, self.scene.scale)
        } else {
            self.grid().tile_h
        }
    }

    /// Number of virtual rows: grouped rows, flat entries, or lines of tiles.
    pub(super) fn virtual_rows(&self) -> usize {
        if self.is_columns_view() {
            return 0;
        }
        if let Some(gl) = self.active_groups() {
            return gl.rows.len();
        }
        let n = self.model.entries.len();
        if self.is_recycle() || self.view == crate::layout::View::Details {
            n
        } else {
            self.grid().rows(n)
        }
    }

    /// Virtual row containing entry `i` (`None` when hidden inside a collapsed group).
    pub(super) fn row_of(&self, i: usize) -> Option<usize> {
        if let Some(gl) = self.active_groups() {
            return gl.entry_to_vrow.get(i).copied().flatten();
        }
        Some(
            if self.is_recycle() || self.view == crate::layout::View::Details {
                i
            } else {
                i / self.grid().cols.max(1)
            },
        )
    }

    /// Entry under window x and list-relative y (`None` on empty margins or inter-card gaps).
    pub(super) fn item_at(&self, x: f32, list_y: f32) -> Option<usize> {
        let row = self.vp.row_at(list_y)?;
        let y_in_row = (list_y + self.vp.offset) - row as f32 * self.vp.row_h;
        let lx = x - self.scene.list_x() as f32;
        let pane = (self.scene.list_w() as f32, self.vp.row_h, self.scene.scale);
        if let Some(gl) = self.active_groups() {
            return gl.entry_at_xy(row, &self.grid(), (lx, y_in_row), pane);
        }
        if self.is_recycle() || self.view == crate::layout::View::Details {
            crate::paint_rows::detail_row_hit((lx, y_in_row), pane).then_some(row)
        } else {
            self.grid()
                .item_at_xy(row, lx, y_in_row, self.model.entries.len())
        }
    }

    /// Switches Details/Grid/Columns keeping the focused (or current folder) entry in view.
    pub(super) fn set_view(&mut self, view: crate::layout::View) {
        if view == self.view {
            return;
        }
        let was_columns = self.view == crate::layout::View::Columns;
        let anchor = self.sel.focus.unwrap_or_else(|| match self.view {
            crate::layout::View::Grid => {
                (self.vp.offset / self.vp.row_h.max(1.0)) as usize * self.grid().cols
            }
            crate::layout::View::Details | crate::layout::View::Columns => {
                (self.vp.offset / self.vp.row_h.max(1.0)) as usize
            }
        });
        self.view = view;
        if !self.settings_open
            && crate::display::opts().per_folder_view
            && !self.is_home()
            && !self.is_recycle()
            && !self.is_tag_view()
        {
            self.folder_prefs.set_view(&self.model.path, view);
            self.folder_prefs.save_default();
        }
        self.save_session();
        if was_columns && !self.is_home() && !self.is_recycle() && !self.is_tag_view() {
            let cur = self.model.path.clone();
            self.view2.miller.clear();
            self.navigate(cur, false);
        } else if view == crate::layout::View::Columns {
            self.sync_miller_to_current();
        }
        self.rebuild_groups();
        self.vp.row_h = self.row_height();
        self.vp.count = self.virtual_rows();
        let row = self.row_of(anchor).unwrap_or(0);
        self.vp.jump_to(row as f32 * self.vp.row_h);
        self.dirty_list = true;
        self.dirty_status = true;
        self.dirty_header = true;
        let _ = self.apply_preview_layout();
    }

    pub(super) fn paint_status(&mut self) -> Result<()> {
        let text = self.status();
        let d = crate::display::opts();
        let show_slider =
            self.view == crate::layout::View::Grid && !self.is_home() && !self.is_recycle();
        self.scene.paint_status(
            &self.gpu,
            &self.fonts,
            &paint::StatusBar {
                text: &text,
                view: self.view,
                hot: self.status_hot,
                preview_open: if self.is_columns_view() {
                    self.view2.miller.show_preview
                } else {
                    self.scene.preview_open
                },
                preview_hot: self.preview_hot,
                split_open: self.scene.split,
                split_hot: self.split_hot,
                group_by: self.view2.group_by,
                group_hot: self.view2.group_hot,
                thumb_size: d.thumb_size,
                show_slider,
                slider_hot: self.view2.slider_hot,
                tasks_count: self.view2.tasks.store.tasks.len(),
                tasks_active: self.view2.tasks.store.active_count(),
                tasks_open: self.view2.tasks.open,
                tasks_hot: self.view2.tasks_hot,
            },
        )
    }

    /// Repaints specific virtual `vrows` without resizing the surface.
    pub(super) fn repaint_vrows_slice(&mut self, vrows: &[usize]) -> Result<()> {
        self.repaint_with(|scene, fonts, icons, entries, style| {
            scene.repaint_rows(fonts, icons, entries, vrows, style)
        })
    }

    fn repaint_with<F>(&mut self, paint: F) -> Result<()>
    where
        F: FnOnce(
            &mut Scene,
            &Fonts,
            &IconCache,
            &[luna_core::FileEntry],
            &crate::paint::RowStyle,
        ) -> Result<()>,
    {
        let recycle = (self.model.path == crate::recycle::RECYCLE_BIN)
            .then_some(self.recycle.visible.as_slice());
        let special = self.is_home() || self.is_recycle();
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
            recycle,
            self.view2
                .active_groups(self.view, special, self.model.searching.is_some()),
            (!self.is_recycle()).then_some(&self.view2.dirsize.current),
            (!self.is_recycle()).then_some(&self.view2.tags.entry_tags),
            (!self.is_recycle() && !self.view2.git.dir_badges.is_empty())
                .then_some(&self.view2.git.dir_badges),
        );
        paint(
            &mut self.scene,
            &self.fonts,
            &self.icons,
            &self.model.entries,
            &style,
        )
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
    groups: Option<&'a crate::group_view::GroupLayout>,
    dir_sizes: Option<&'a std::collections::HashMap<String, u64>>,
    item_tags: Option<&'a crate::paint_rows::EntryTags>,
    git_badges: Option<&'a std::collections::HashMap<String, luna_core::git::GitBadge>>,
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
        vrows: groups.map(|g| g.rows.as_slice()),
        dir_sizes,
        item_tags,
        git_badges,
    }
}
