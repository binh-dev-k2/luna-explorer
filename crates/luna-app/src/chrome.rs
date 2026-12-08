//! Toolbar and content header painting.
#[path = "chrome_status.rs"]
mod status;
use super::view::local_hour;
use super::*;
use status::up_target;

pub(super) fn up_target_of(cur: &str) -> Option<String> {
    up_target(cur)
}

impl App {
    pub(super) fn render(&mut self) -> Result<()> {
        if self.holding_frame() {
            return Ok(());
        }
        self.frame_dirty = false;
        let queued_rows = std::mem::take(&mut self.dirty_rows);
        if !self.first_frame_done && !self.initial_icons_waited {
            self.wait_initial_icons();
        }
        crate::perf::record_render();
        let (_fspan, _rspan) = (crate::perf::frame_span(), crate::bench_span("render_total"));
        let sync_watch = self.dirty_list || self.dirty_chrome;
        let sync_uia_now = sync_watch || !self.vp.is_animating();
        if self.is_columns_view()
            && self.view2.miller.scroll_dirty
            && !self.dirty_list
            && !self.dirty_chrome
            && !self.dirty_toolbar
            && !self.dirty_header
            && !self.dirty_status
            && !self.dirty_preview
            && !self.dirty_tabs
        {
            let only = self.view2.miller.dirty_col;
            self.view2.miller.scroll_dirty = false;
            self.view2.miller.dirty_col = None;
            self.paint_miller_list(only)?;
            return self.commit_frame(sync_uia_now, false);
        }
        self.paint_active_pane(sync_watch, &queued_rows)?;
        if std::mem::take(&mut self.split_refresh_other)
            && self.scene.split
            && self.split_other.is_some()
        {
            self.focus_other()?;
            self.paint_active_pane(true, &[])?;
            self.focus_other()?;
        }
        self.commit_frame(sync_uia_now, true)
    }

    fn commit_frame(&mut self, sync_uia_now: bool, notify_uia: bool) -> Result<()> {
        // SAFETY: Commits this thread's pending composition changes once per frame.
        let res = {
            let _s = crate::bench_span("dcomp_commit");
            crate::perf::record_commit();
            unsafe { self.gpu.dcomp.Commit() }
        };
        crate::perf::flush_if_due(false);
        if res.is_err() || crate::perf::sustained_gpu_overload() {
            let _ = self.check_gpu_health();
        }
        if notify_uia {
            self.after_dcomp_commit(sync_uia_now);
        }
        res
    }

    fn paint_active_pane(&mut self, sync_watch: bool, queued_rows: &[usize]) -> Result<()> {
        if sync_watch {
            self.sync_watchers();
        }
        if self.dirty_list {
            let _s = crate::bench_span("invalidate_list");
            self.vp.row_h = self.row_height();
            self.vp.count = self.virtual_rows();
            self.vp.reclamp();
            if !self.is_columns_view() {
                self.scene.invalidate_list(self.vp.content_height())?;
            }
            self.dirty_list = false;
        }
        if self.dirty_chrome {
            self.paint_toolbar()?;
            self.paint_content_header()?;
            self.scene.set_home_mode(self.is_home())?;
            self.paint_active_notice()?;
            self.paint_sidebar()?;
            self.paint_status()?;
            self.paint_preview()?;
            self.paint_tabs()?;
            self.paint_tasks_panel()?;
            self.paint_overlay()?;
        } else {
            if self.dirty_toolbar {
                self.paint_toolbar()?;
            }
            if self.dirty_header {
                self.paint_content_header()?;
            }
            if self.dirty_status {
                self.paint_status()?;
            }
            if self.dirty_preview {
                self.paint_preview()?;
            }
            if self.dirty_tabs {
                self.paint_tabs()?;
            }
        }
        self.dirty_chrome = false;
        self.dirty_toolbar = false;
        self.dirty_header = false;
        self.dirty_status = false;
        self.dirty_preview = false;
        self.dirty_tabs = false;
        self.icons.drain_ready();
        if self.is_columns_view() {
            self.view2.miller.scroll_dirty = false;
            self.view2.miller.dirty_col = None;
            self.paint_miller_list(None)?;
            let zero_vp = Viewport::new(self.vp.row_h, 0, self.vp.height);
            return self.scene.sync_thumb(&self.gpu, &self.fonts, &zero_vp);
        }
        let fill_buffer = self.scroll_pace.take_buffer_fill();
        if !sync_watch && !fill_buffer && self.scene.covers_scroll(&self.vp) {
            self.scene.apply_scroll_offset(&self.gpu, self.vp.offset)?;
            if !queued_rows.is_empty() {
                self.repaint_vrows_slice(queued_rows)?;
            }
            if !self.first_frame_done {
                self.send_thumb_requests();
                self.icons.flush_requests();
            }
        } else {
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
            let _s = crate::bench_span("sync_list");
            let painted = self.scene.sync_list(
                &self.gpu,
                &self.fonts,
                &self.icons,
                &self.model.entries,
                &self.vp,
                &style,
                self.scroll_pace.fast,
            )?;
            if !queued_rows.is_empty() {
                self.scene.repaint_rows(
                    &self.fonts,
                    &self.icons,
                    &self.model.entries,
                    queued_rows,
                    &style,
                )?;
            }
            if painted > 0 || !queued_rows.is_empty() {
                self.send_thumb_requests();
                self.icons.flush_requests();
            }
        }
        let _s = crate::bench_span("sync_thumb");
        self.scene.sync_thumb(&self.gpu, &self.fonts, &self.vp)
    }

    fn after_dcomp_commit(&mut self, sync_uia_now: bool) {
        if !self.first_frame_done {
            crate::bench_note(
                "first_frame_glyphs",
                &crate::bench_take_first_glyphs().to_string(),
            );
        }
        crate::bench_mark("first_commit");
        if !self.first_frame_done {
            self.first_frame_done = true;
            if self.icons.attach_hwnd(self.hwnd.0 as usize) {
                // SAFETY: Catch any icon reply that completed between the 40ms wait and arming HWND.
                let _ = unsafe {
                    PostMessageW(
                        Some(self.hwnd),
                        crate::icons::WM_ICONS_READY,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            } else {
                crate::bench_mark("icons_ready");
            }
            // SAFETY: Posts deferred post-first-frame setup once to our own UI-thread window.
            let _ =
                unsafe { PostMessageW(Some(self.hwnd), WM_POST_FIRST_FRAME, WPARAM(0), LPARAM(0)) };
        }
        if sync_uia_now {
            self.sync_uia();
        }
    }

    pub(super) fn paint_toolbar(&mut self) -> Result<()> {
        let enabled = [
            self.history.can_back(),
            self.history.can_forward(),
            up_target(&self.model.path).is_some(),
            true,
        ];
        let cur = self.model.path.clone();
        let query = self
            .model
            .searching
            .as_deref()
            .unwrap_or(self.model.filter());
        if self.view2.search_field.text() != query {
            self.view2.search_field.set_text(query);
        }
        let (sc0, _) = crate::layout::search_scope_x(self.scene.width as f32, self.scene.scale);
        let (sx0, _) = crate::layout::search_box_x(self.scene.width as f32, self.scene.scale);
        let avail = (sc0 - sx0 - 42.0 * self.scene.scale).max(20.0);
        let sf_view = self.view2.search_field.view(avail, |t| {
            luna_ui::measure(&self.gpu.dwrite, &self.fonts.body, t).unwrap_or(0.0)
        });
        let tag_label = cur
            .strip_prefix(luna_core::tags::TAG_PREFIX)
            .and_then(|id| self.view2.tags.tag_display_name(id));
        let root_glyph = super_menu::root_glyph(&cur, &self.drives);
        self.scene.paint_toolbar(
            &self.gpu,
            &self.fonts,
            (cur.as_str(), root_glyph),
            enabled,
            (
                query,
                self.search_active,
                &sf_view,
                self.model.search_scope,
                self.model.filter_error.is_some(),
            ),
            self.hot,
            self.edit.address_view(),
            tag_label.as_deref(),
            &self.mtp.devices,
        )
    }

    /// Home page, or the folder summary + column header.
    pub(super) fn paint_content_header(&mut self) -> Result<()> {
        if self.is_home() {
            let page = crate::scene::HomePage {
                cards: &self.home_cards,
                sections: &self.home_sections,
                hover: self.home_hover,
                greeting: home::greeting(local_hour()),
            };
            return self
                .scene
                .paint_home(&self.gpu, &self.fonts, &self.icons, &page);
        }
        let summary = self.summary();
        let actionbar = self.actionbar_state();
        self.scene.paint_header(
            &self.gpu,
            &self.fonts,
            self.model.sort,
            self.model.descending,
            &summary,
            &actionbar,
            self.header_hot,
        )
    }

    /// Tracks which toolbar control / column header is under the pointer and repaints only
    /// that strip when it changes.
    pub(super) fn update_hot(&mut self, x: f32, y: f32) -> Result<()> {
        if self.drag_grab.is_some() {
            return Ok(());
        }
        let hit = if x >= 0.0 && y >= 0.0 {
            self.hit(x, y)
        } else {
            Hit::Nothing
        };
        let (button, crumb, super_menu) = match hit {
            Hit::Button(b) => (Some(b), None, false),
            Hit::Crumb(i) => (None, Some(i), false),
            Hit::SuperMenu => (None, None, true),
            _ => (None, None, false),
        };
        let header = match hit {
            Hit::Header(k) if !self.is_home() => Some(k),
            _ => None,
        };
        if button != self.hot.button || crumb != self.hot.crumb || super_menu != self.hot.super_menu
        {
            self.hot = paint::Hot {
                button,
                super_menu,
                crumb,
                pressed: false,
            };
            self.dirty_toolbar = true;
        }
        let status = match hit {
            Hit::ViewButton(v) => Some(v),
            _ => None,
        };
        let tab_hot = match hit {
            Hit::Tab(t) => Some(t),
            _ => None,
        };
        if tab_hot != self.tab_hot {
            self.tab_hot = tab_hot;
            self.dirty_tabs = true;
        }
        let split_hot = hit == Hit::SplitToggle;
        if split_hot != self.split_hot {
            self.split_hot = split_hot;
            self.dirty_status = true;
        }
        let preview_hot = hit == Hit::PreviewToggle;
        if preview_hot != self.preview_hot {
            self.preview_hot = preview_hot;
            self.dirty_status = true;
        }
        let preview_close_hot = hit == Hit::PreviewClose;
        if !self.is_columns_view() && preview_close_hot != self.preview_close_hot {
            self.preview_close_hot = preview_close_hot;
            self.dirty_preview = true;
        }
        let action_hot = match hit {
            Hit::ActionBar(a) if !self.is_home() => Some(a),
            _ => None,
        };
        let filter_hot = hit == Hit::FilterToggle && !self.is_home();
        if action_hot != self.view2.action_hot || filter_hot != self.view2.filter_hot {
            self.view2.action_hot = action_hot;
            self.view2.filter_hot = filter_hot;
            self.dirty_header = true;
        }
        let group_hot = hit == Hit::GroupToggle;
        let tasks_hot = hit == Hit::TasksToggle;
        if group_hot != self.view2.group_hot || tasks_hot != self.view2.tasks_hot {
            self.view2.group_hot = group_hot;
            self.view2.tasks_hot = tasks_hot;
            self.dirty_status = true;
        }
        let slider_hot = hit == Hit::ThumbSlider;
        if slider_hot != self.view2.slider_hot {
            self.view2.slider_hot = slider_hot;
            self.dirty_status = true;
        }
        if status != self.status_hot {
            self.status_hot = status;
            self.dirty_status = true;
        }
        if header != self.header_hot {
            self.header_hot = header;
            self.dirty_header = true;
        }
        let dirty = self.dirty_toolbar
            || self.dirty_header
            || self.dirty_status
            || self.dirty_tabs
            || self.dirty_preview;
        if dirty {
            self.request_frame();
        }
        Ok(())
    }
}
