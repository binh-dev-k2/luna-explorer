//! Small UI motion: the Settings card opening, spring toggles, sliding segmented pills and
//! the sidebar selection marker. Navigation and clicks have no transition: the frame stays
//! and only the data changes.

use super::*;
use crate::settings_panel::{build_layout, SettingsAnim, SettingsTab};
use luna_ui::motion::{enabled, Spring};

#[derive(Default)]
pub(super) struct MotionState {
    pub settings_t: f32,
    pub settings_closing: bool,
    pub settings_nav_y: Spring,
    pub settings_tab_slide: f32,
    pub toggle_s: [Spring; 8],
    pub seg_theme: Spring,
    pub seg_lang: Spring,
    pub seg_density: Spring,
    pub seg_view: Spring,
    pub sidebar_y: Spring,
}

impl App {
    pub(super) fn motion_active(&self) -> bool {
        let m = &self.motion;
        (self.settings_open && (m.settings_closing || m.settings_t < 0.999))
            || m.settings_nav_y.is_active()
            || m.settings_tab_slide.abs() > 0.25
            || m.toggle_s.iter().any(Spring::is_active)
            || m.seg_theme.is_active()
            || m.seg_lang.is_active()
            || m.seg_density.is_active()
            || m.seg_view.is_active()
            || m.sidebar_y.is_active()
    }

    pub(super) fn sync_sidebar_spring(&mut self) {
        let cur = self.model.path.as_str();
        if let Some(it) = self
            .side_items
            .iter()
            .find(|it| crate::sidebar::is_current(it, cur))
        {
            let place_dip = crate::layout::sidebar_dips(crate::display::opts().density).0;
            let mid = it.top + place_dip * self.scene.scale * 0.5;
            self.motion.sidebar_y.set_target(mid);
        } else {
            self.motion.sidebar_y.initialized = false;
        }
    }

    /// Snaps or updates target positions for Settings switches & segmented pills.
    pub(super) fn sync_settings_springs(&mut self, snap: bool) {
        let d = crate::display::opts();
        let vals = [
            d.visual_effects,
            d.smooth_scroll,
            d.hidden,
            d.extensions,
            d.thumbnails,
            d.search_index,
            d.autostart,
            d.confirm_recycle,
        ];
        for (sp, on) in self.motion.toggle_s.iter_mut().zip(vals) {
            let target = if on { 1.0 } else { 0.0 };
            if snap {
                sp.snap(target);
            } else {
                sp.set_target(target);
            }
        }
        let th = match d.theme {
            luna_ui::palette::Mode::System => 0.0,
            luna_ui::palette::Mode::Light => 1.0,
            luna_ui::palette::Mode::Dark => 2.0,
        };
        let ln = match d.lang {
            crate::i18n::Lang::English => 0.0,
            crate::i18n::Lang::Vietnamese => 1.0,
        };
        let dn = match d.density {
            crate::display::Density::Compact => 0.0,
            crate::display::Density::Normal => 1.0,
            crate::display::Density::Spacious => 2.0,
        };
        let vw = match d.view {
            crate::layout::View::Details => 0.0,
            crate::layout::View::Grid => 1.0,
            crate::layout::View::Columns => 2.0,
        };
        if snap {
            self.motion.seg_theme.snap(th);
            self.motion.seg_lang.snap(ln);
            self.motion.seg_density.snap(dn);
            self.motion.seg_view.snap(vw);
            let cy = self.settings_tab_center_y(self.settings_tab);
            self.motion.settings_nav_y.snap(cy);
        } else {
            self.motion.seg_theme.set_target(th);
            self.motion.seg_lang.set_target(ln);
            self.motion.seg_density.set_target(dn);
            self.motion.seg_view.set_target(vw);
            let cy = self.settings_tab_center_y(self.settings_tab);
            self.motion.settings_nav_y.set_target(cy);
        }
    }

    pub(super) fn settings_tab_center_y(&self, tab: SettingsTab) -> f32 {
        let l = build_layout(
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
            tab,
            &crate::display::opts(),
            &crate::settings_panel::SettingsContext::default(),
        );
        l.nav
            .iter()
            .find(|(t, _)| *t == tab)
            .map_or(0.0, |(_, (_, y0, _, y1))| (y0 + y1) * 0.5)
    }

    pub(super) fn settings_anim_snapshot(&self) -> SettingsAnim<'_> {
        SettingsAnim {
            open_t: self.motion.settings_t,
            nav_y: self
                .motion
                .settings_nav_y
                .initialized
                .then_some(self.motion.settings_nav_y.value),
            tab_slide_dy: self.motion.settings_tab_slide,
            toggle_t: self.motion.toggle_s.map(|s| s.value),
            seg_theme: self
                .motion
                .seg_theme
                .initialized
                .then_some(self.motion.seg_theme.value),
            seg_lang: self
                .motion
                .seg_lang
                .initialized
                .then_some(self.motion.seg_lang.value),
            seg_density: self
                .motion
                .seg_density
                .initialized
                .then_some(self.motion.seg_density.value),
            seg_view: self
                .motion
                .seg_view
                .initialized
                .then_some(self.motion.seg_view.value),
            ripples: &[],
        }
    }

    pub(super) fn step_motion(&mut self, dt: f32) -> Result<bool> {
        let mut need_settings = false;
        if self.settings_open {
            if !enabled() {
                if self.motion.settings_closing {
                    self.settings_open = false;
                    self.motion.settings_closing = false;
                    self.motion.settings_t = 0.0;
                } else {
                    self.motion.settings_t = 1.0;
                }
                self.motion.settings_tab_slide = 0.0;
                need_settings = true;
            } else {
                let rate = dt / 0.19;
                if self.motion.settings_closing {
                    self.motion.settings_t = (self.motion.settings_t - rate).max(0.0);
                    need_settings = true;
                    if self.motion.settings_t <= 0.01 {
                        self.settings_open = false;
                        self.motion.settings_closing = false;
                        self.motion.settings_t = 0.0;
                    }
                } else if self.motion.settings_t < 1.0 {
                    self.motion.settings_t = (self.motion.settings_t + rate).min(1.0);
                    need_settings = true;
                }
                if self.motion.settings_tab_slide.abs() > 0.25 {
                    let decay = (-dt * 18.0).exp();
                    self.motion.settings_tab_slide *= decay;
                    if self.motion.settings_tab_slide.abs() <= 0.25 {
                        self.motion.settings_tab_slide = 0.0;
                    }
                    need_settings = true;
                }
                if self.motion.settings_nav_y.step(dt, 24.0, 0.86) {
                    need_settings = true;
                }
                for sp in &mut self.motion.toggle_s {
                    if sp.step(dt, 26.0, 0.78) {
                        need_settings = true;
                    }
                }
                for sp in [
                    &mut self.motion.seg_theme,
                    &mut self.motion.seg_lang,
                    &mut self.motion.seg_density,
                    &mut self.motion.seg_view,
                ] {
                    if sp.step(dt, 24.0, 0.85) {
                        need_settings = true;
                    }
                }
            }
        }
        if need_settings {
            self.paint_overlay()?;
        }
        let mut sidebar_moved = false;
        if self.motion.sidebar_y.step(dt, 24.0, 0.86) {
            self.paint_sidebar()?;
            sidebar_moved = true;
        }
        Ok(need_settings || sidebar_moved)
    }

    pub(super) fn request_frame(&mut self) {
        self.frame_dirty = true;
    }

    pub(super) fn request_frame_ok(&mut self) -> Result<()> {
        self.frame_dirty = true;
        Ok(())
    }

    /// Queues entry indices for a single coalesced `BeginDraw`/`EndDraw` repaint on the next tick.
    pub(super) fn queue_row_repaint(&mut self, rows: &[usize]) {
        for &i in rows {
            if let Some(vr) = self.row_of(i) {
                self.dirty_rows.push(vr);
            }
        }
        self.frame_dirty = true;
    }

    /// Queues a range of virtual row indices for coalesced repaint on the next tick.
    pub(super) fn queue_vrow_range(&mut self, range: std::ops::Range<usize>) {
        self.dirty_rows.extend(range);
        self.frame_dirty = true;
    }

    pub(super) fn tick_frame(&mut self) -> Result<()> {
        let now = Instant::now();
        // The first frame after idle has no real previous frame: a stale `last_tick` would make
        // one huge step and fling springs past their target.
        let dt = self
            .last_tick
            .map(|t| (now - t).as_secs_f32())
            .filter(|&d| d <= 0.1)
            .unwrap_or(1.0 / 120.0);
        self.last_tick = Some(now);
        let prev_off = self.vp.offset.round();
        let was_anim = self.vp.is_animating();
        self.vp.step(dt);
        let motion = self.step_motion(dt)?;
        let settled = was_anim && !self.vp.is_animating();
        let moved = self.vp.offset.round() != prev_off;
        if moved
            || settled
            || motion
            || self.frame_dirty
            || !self.dirty_rows.is_empty()
            || self.view2.miller.scroll_dirty
            || self.dirty_list
            || self.dirty_chrome
            || self.dirty_status
            || self.dirty_preview
            || self.dirty_toolbar
            || self.dirty_header
            || self.dirty_tabs
        {
            self.render()
        } else {
            Ok(())
        }
    }
}
