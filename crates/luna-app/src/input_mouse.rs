//! Left-button mouse handling and hit testing for the main window.

use super::*;

impl App {
    /// Toolbar uses window coordinates; header/list use coordinates right of the sidebar.
    pub(super) fn hit(&self, x: f32, y: f32) -> Hit {
        let s = self.scene.scale;
        let lx = x - self.scene.sidebar_w as f32;
        let status_y = self.scene.status_y() as f32;
        if y >= status_y && y < status_y + self.scene.status_h() as f32 && lx >= 0.0 {
            let w = self.scene.content_w() as f32;
            let show_slider =
                self.view == crate::layout::View::Grid && !self.is_home() && !self.is_recycle();
            if !self.view2.tasks.store.tasks.is_empty() {
                let (tka, tkb) = crate::layout::tasks_button_x(w, s, show_slider);
                if lx >= tka && lx < tkb {
                    return Hit::TasksToggle;
                }
            }
            if show_slider {
                let (ta, tb) = crate::layout::thumb_slider_x(w, s);
                if lx >= ta - 4.0 * s && lx <= tb + 4.0 * s {
                    return Hit::ThumbSlider;
                }
            }
            let (ga, gb) = crate::layout::group_button_x(w, s);
            if lx >= ga && lx < gb {
                return Hit::GroupToggle;
            }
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
            let strip = crate::tabstrip::layout_scrolled(
                self.tabs.len(),
                self.scene.width as f32,
                s,
                self.tab_scroll_x,
            );
            return crate::tabstrip::hit(&strip, x, s).map_or(Hit::Nothing, Hit::Tab);
        }
        let ty = self.scene.toolbar_y() as f32;
        let th = self.scene.toolbar_row_h() as f32;
        if y >= ty && y < ty + th {
            return hit_test(x, y - ty, self.scene.width as f32, s, &self.scene.crumbs);
        }
        if self.scene.preview_w > 0
            && x >= (self.scene.width - self.scene.preview_w) as f32
            && y >= self.scene.content_top() as f32
            && y < status_y
        {
            let px = x - (self.scene.width - self.scene.preview_w) as f32;
            let py = y - self.scene.content_top() as f32;
            if crate::preview_pane::close_hit(px, py, self.scene.preview_w as f32, s) {
                return Hit::PreviewClose;
            }
            return Hit::PreviewArea;
        }
        let lx = x - self.scene.list_x() as f32;
        if lx < 0.0 || lx >= self.scene.list_w() as f32 || y >= status_y {
            return Hit::Nothing;
        }
        if self.miller_preview_close_hit(x, y) {
            return Hit::PreviewClose;
        }
        let content_y = y - self.scene.content_top() as f32 + th;
        match hit_test(lx, content_y, self.scene.list_w() as f32, s, &[]) {
            Hit::Scrollbar if self.is_columns_view() => Hit::List,
            // Grid header and Recycle Bin use fixed headers rather than resizable folder columns.
            Hit::ColumnEdge(_) if self.view == crate::layout::View::Grid || self.is_recycle() => {
                Hit::Nothing
            }
            Hit::Header(_) if self.is_recycle() => {
                crate::recycle::header_column(lx, self.scene.list_w() as f32, s)
                    .map_or(Hit::Nothing, Hit::Header)
            }
            Hit::Header(_) if self.view == crate::layout::View::Grid => {
                crate::layout::sort_chip_at(lx, s).map_or(Hit::Nothing, Hit::Header)
            }
            other => other,
        }
    }

    pub(super) fn on_left_down(&mut self, x: f32, y: f32, double: bool, keys: usize) -> Result<()> {
        if self.confirm_open() {
            return self.confirm_click(x, y);
        }
        if self.conflict_open() {
            return self.conflict_click(x, y);
        }
        if self.prompt_click(x, y) {
            return Ok(());
        }
        if self.tool_open() {
            return self.tool_click(x, y);
        }
        if self.settings_open {
            return self.settings_click(x, y);
        }
        if self.menu_click(x, y)?
            || self.launcher_click(x, y)?
            || self.tag_popup_click(x, y)?
            || self.filter_popup_click(x, y)?
            || self.tasks_click(x, y)?
        {
            return Ok(());
        }
        if self.edit_click(x, y, double)? {
            return Ok(());
        }
        if y >= self.scene.content_top() as f32
            && y < self.scene.status_y() as f32
            && self.scene.split_divider_hit(x)
        {
            self.view2.split_drag = true;
            // SAFETY: Captures pointer while dragging split pane divider.
            unsafe { SetCapture(self.hwnd) };
            return Ok(());
        }
        if self.folder_err_or_git_click(x, y)? {
            return Ok(());
        }
        if !self.shortcuts_open {
            // A click in the other pane focuses it first; the click then acts there.
            self.focus_pane_at(x, y)?;
        }
        if self.shortcuts_open {
            self.toggle_shortcuts();
            return self.request_frame_ok();
        }
        if let Some(i) = self.home_hit(x, y) {
            self.open_card(i);
            return self.request_frame_ok();
        }
        if matches!(
            self.hit(x, y),
            Hit::Button(_) | Hit::Crumb(_) | Hit::SuperMenu
        ) {
            self.hot.pressed = true;
            self.dirty_toolbar = true;
        }
        let s = self.scene.scale;
        match self.sidebar_hit(x, y) {
            Some(sidebar::SideHit::PagePrev) => {
                self.focus_search(false);
                return self.step_sidebar_page(-1);
            }
            Some(sidebar::SideHit::PageNext) => {
                self.focus_search(false);
                return self.step_sidebar_page(1);
            }
            Some(sidebar::SideHit::Section(sec)) => {
                self.focus_search(false);
                self.toggle_sidebar_section(sec)?;
                return Ok(());
            }
            Some(sidebar::SideHit::Item(i)) => {
                if self.side_items[i].kind == sidebar::ItemKind::NewTag {
                    self.focus_search(false);
                    let ax = self.scene.sidebar_w as f32 + 8.0 * s;
                    return self.open_tag_creator(ax, y, Vec::new());
                }
                self.press_pin(i);
                if self.side_items[i].missing {
                    self.flash = Some(crate::i18n::ts("Item no longer exists").to_owned());
                    self.dirty_status = true;
                    return self.request_frame_ok();
                }
                if let sidebar::ItemKind::Favorite { is_dir: false } = self.side_items[i].kind {
                    if let Some(p) = self.side_items[i].path.clone() {
                        self.open_default_file(&p);
                        return Ok(());
                    }
                }
                if let Some(path) = self.side_items[i].path.clone() {
                    self.navigate(path, true);
                    return self.request_frame_ok();
                }
            }
            None => {}
        }
        let hit = self.hit(x, y);
        self.focus_search(hit == Hit::Search || hit == Hit::SearchScope);
        if hit != Hit::PreviewArea {
            self.preview_ui.focused = false;
            self.preview_ui.hex_editing = false;
        }
        match hit {
            Hit::Search => self.request_frame_ok(),
            Hit::SearchScope => self.open_search_scope_menu(),
            Hit::Button(b) => {
                self.press(b);
                self.request_frame_ok()
            }
            Hit::SuperMenu => self.open_super_menu(),
            Hit::Crumb(i) => {
                if let Some(p) = self.scene.crumb_path(i).map(str::to_owned) {
                    self.navigate(p, true);
                }
                self.request_frame_ok()
            }
            Hit::Header(key) => {
                self.model.set_sort(key);
                if crate::display::opts().per_folder_sort
                    && !self.is_home()
                    && !self.is_recycle()
                    && !self.is_tag_view()
                {
                    self.folder_prefs.set_sort_group(
                        &self.model.path,
                        self.model.sort,
                        self.model.descending,
                        self.view2.group_by,
                    );
                    self.folder_prefs.save_default();
                }
                if self.is_recycle() {
                    self.sync_recycle_view();
                }
                self.rebuild_groups();
                self.sel.reset(self.model.entries.len());
                self.dirty_list = true;
                self.dirty_chrome = true;
                self.request_frame_ok()
            }
            Hit::ActionBar(act) => self.on_action(act),
            Hit::FilterToggle => self.toggle_filter_popup(),
            Hit::TasksToggle => self.toggle_tasks_panel(),
            Hit::GroupToggle => self.cycle_group_by(),
            Hit::ThumbSlider => {
                self.view2.slider_drag = true;
                // SAFETY: Captures mouse on main window while scrubbing thumbnail size slider.
                unsafe { SetCapture(self.hwnd) };
                let lx = x - self.scene.sidebar_w as f32;
                let px = self.slider_size_at(lx);
                self.set_thumb_size(px, false)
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
                self.request_frame_ok()
            }
            Hit::List => {
                if self.miller_click(x, y, double)? {
                    return Ok(());
                }
                let list_y = y - self.scene.list_top() as f32;
                if !double {
                    if let Some(key) = self
                        .vp
                        .row_at(list_y)
                        .and_then(|vr| self.active_groups().and_then(|g| g.header_at(vr)))
                        .map(str::to_owned)
                    {
                        return self.toggle_group_header(&key);
                    }
                }
                let row = self.item_at(x, list_y);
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
                    return self.request_frame_ok();
                }
                if row.is_none() && !double {
                    self.start_rubber(x, y, ctrl);
                }
                Ok(())
            }
            Hit::Address => self.start_address(),
            Hit::Tab(t) => {
                self.on_tab_hit(t)?;
                if let crate::tabstrip::TabHit::Tab(i) = t {
                    self.press_tab(i, x);
                }
                self.request_frame_ok()
            }
            Hit::ColumnEdge(col) => self.start_col_drag(col, double),
            Hit::SplitToggle => {
                self.toggle_split()?;
                self.request_frame_ok()
            }
            Hit::PreviewToggle => {
                self.toggle_preview()?;
                self.request_frame_ok()
            }
            Hit::PreviewClose => {
                self.close_preview()?;
                self.request_frame_ok()
            }
            Hit::PreviewArea => {
                if self.preview_drive_click(x, y) {
                    return self.request_frame_ok();
                }
                self.preview_click(x, y)
            }
            Hit::ViewButton(v) => {
                self.set_view(v);
                self.request_frame_ok()
            }
            Hit::Nothing => Ok(()),
        }
    }
}
