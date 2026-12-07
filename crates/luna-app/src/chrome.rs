//! Toolbar and content header painting.

#[path = "chrome_status.rs"]
mod status;

use super::view::local_hour;
use super::*;
use status::up_target;

impl App {
    pub(super) fn render(&mut self) -> Result<()> {
        if self.holding_frame() {
            return Ok(());
        }
        if !self.first_frame_done && !self.initial_icons_waited {
            self.wait_initial_icons();
        }
        let _rspan = crate::bench_span("render_total");
        self.sync_watchers();
        if self.dirty_list {
            let _s = crate::bench_span("invalidate_list");
            self.vp.row_h = self.row_height();
            self.vp.count = self.virtual_rows();
            self.vp.reclamp();
            self.scene.invalidate_list(self.vp.content_height())?;
            self.dirty_list = false;
        }
        if self.dirty_chrome {
            {
                let _s = crate::bench_span("paint_toolbar");
                self.paint_toolbar()?;
            }
            {
                let _s = crate::bench_span("paint_header");
                self.paint_content_header()?;
            }
            self.scene.set_home_mode(self.is_home())?;
            self.scene
                .set_notice(&self.gpu, &self.fonts, self.notice().as_deref())?;
            {
                let _s = crate::bench_span("paint_sidebar");
                self.paint_sidebar()?;
            }
            {
                let _s = crate::bench_span("paint_status");
                self.paint_status()?;
            }
            {
                let _s = crate::bench_span("paint_preview");
                self.paint_preview()?;
            }
            {
                let _s = crate::bench_span("paint_tabs");
                self.paint_tabs()?;
            }
            {
                let _s = crate::bench_span("paint_overlay");
                self.paint_overlay()?;
            }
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
        if self.is_columns_view() {
            self.paint_miller_list()?;
            let zero_vp = Viewport::new(self.vp.row_h, 0, self.vp.height);
            self.scene.sync_thumb(&self.gpu, &self.fonts, &zero_vp)?;
            // SAFETY: Commits this thread's pending composition changes.
            let res = unsafe { self.gpu.dcomp.Commit() };
            self.after_dcomp_commit();
            return res;
        }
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
            self.view2.active_groups(self.view, special),
            (!self.is_recycle()).then_some(&self.view2.dirsize.current),
            (!self.is_recycle()).then_some(&self.view2.tags.entry_tags),
        );
        {
            let _s = crate::bench_span("sync_list");
            self.scene.sync_list(
                &self.fonts,
                &self.icons,
                &self.model.entries,
                &self.vp,
                &style,
            )?;
        }
        {
            let _s = crate::bench_span("sync_thumb");
            self.scene.sync_thumb(&self.gpu, &self.fonts, &self.vp)?;
        }
        if self.first_frame_done {
            self.send_thumb_requests();
            self.icons.flush_requests();
        }
        // SAFETY: Commits this thread's pending composition changes.
        let res = {
            let _s = crate::bench_span("dcomp_commit");
            unsafe { self.gpu.dcomp.Commit() }
        };
        self.after_dcomp_commit();
        res
    }

    fn after_dcomp_commit(&mut self) {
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
        self.sync_uia();
    }

    pub(super) fn paint_toolbar(&mut self) -> Result<()> {
        let enabled = [
            self.history.can_back(),
            self.history.can_forward(),
            up_target(&self.model.path).is_some(),
            true,
        ];
        let cur = self.model.path.clone();
        let tag_label = cur
            .strip_prefix(luna_core::tags::TAG_PREFIX)
            .and_then(|id| self.view2.tags.tag_display_name(id));
        self.scene.paint_toolbar(
            &self.gpu,
            &self.fonts,
            &cur,
            enabled,
            (
                self.model
                    .searching
                    .as_deref()
                    .unwrap_or(self.model.filter()),
                self.search_active,
            ),
            self.hot,
            self.edit.address_view(),
            tag_label.as_deref(),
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
        let (button, crumb) = match hit {
            Hit::Button(b) => (Some(b), None),
            Hit::Crumb(i) => (None, Some(i)),
            _ => (None, None),
        };
        let header = match hit {
            Hit::Header(k) if !self.is_home() => Some(k),
            _ => None,
        };
        if button != self.hot.button || crumb != self.hot.crumb {
            self.hot = paint::Hot {
                button,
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
        let action_hot = match hit {
            Hit::ActionBar(a) if !self.is_home() => Some(a),
            _ => None,
        };
        if action_hot != self.view2.action_hot {
            self.view2.action_hot = action_hot;
            self.dirty_header = true;
        }
        let group_hot = hit == Hit::GroupToggle;
        if group_hot != self.view2.group_hot {
            self.view2.group_hot = group_hot;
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
        if self.dirty_toolbar || self.dirty_header || self.dirty_status || self.dirty_tabs {
            self.render()?;
        }
        Ok(())
    }

    /// Home card under a window point (only while Home is shown).
    pub(super) fn home_hit(&self, x: f32, y: f32) -> Option<usize> {
        if !self.is_home() {
            return None;
        }
        let (lx, ly) = (
            x - self.scene.list_x() as f32,
            y - self.scene.content_top() as f32,
        );
        if lx < 0.0 || ly < 0.0 {
            return None;
        }
        home::hit(&self.home_cards, lx, ly)
    }
}
