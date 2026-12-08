//! Settings card: open/close, hover, applying a choice and saving it.

use super::*;
use crate::display::{self, Display};
use crate::settings_panel::{self, Choice};

/// `VK_OEM_COMMA`: Ctrl+, opens settings like most desktop apps.
const VK_COMMA: u16 = 0xBC;

impl App {
    /// The shortcut reference or the settings card covers the window.
    pub(super) fn overlay_open(&self) -> bool {
        self.shortcuts_open
            || self.settings_open
            || self.launcher_open()
            || self.confirm_open()
            || self.conflict_open()
            || self.prompt_open()
            || self.tool_open()
    }

    pub(super) fn toggle_settings(&mut self) {
        let anim_on = luna_ui::motion::enabled();
        if !self.settings_open {
            self.thumbs.refresh_disk_bytes();
            self.refresh_system_display_opts();
            self.settings_open = true;
            self.motion.settings_closing = false;
            self.motion.settings_t = if anim_on { 0.05 } else { 1.0 };
            self.sync_settings_springs(true);
        } else if anim_on && !self.motion.settings_closing {
            self.motion.settings_closing = true;
        } else {
            self.settings_open = false;
            self.motion.settings_closing = false;
            self.motion.settings_t = 0.0;
        }
        self.shortcuts_open = false;
        self.settings_hot = None;
        self.settings_scroll = 0.0;
        self.recording_hotkey = false;
        self.hotkey_msg = None;
        self.last_tick = None;
        self.dirty_chrome = true;
    }

    pub(super) fn settings_context(&self) -> settings_panel::SettingsContext {
        settings_panel::SettingsContext {
            scroll: self.settings_scroll,
            thumb_cache_bytes: self.thumbs.disk_bytes,
            index_excludes: self.prefs.index_excludes.clone(),
            index_count: self.view2.index.index.total_entries(),
            index_building: self.view2.index.building,
            index_battery_paused: self.view2.index.battery_paused,
            launcher_hotkey: self.prefs.launcher_hotkey.clone(),
            recording_hotkey: self.recording_hotkey,
            hotkey_msg: self.hotkey_msg.clone(),
            hidden_launcher: self.view2.launcher_prefs.hidden.clone(),
            admin_logs: luna_core::admin_log::default_log_path()
                .map(|p| luna_core::admin_log::read_recent(&p, 20))
                .unwrap_or_default(),
            bench_running: self.view2.bench.running,
            bench_status: self.view2.bench.status.clone(),
            bench_report: self.view2.bench.report.clone(),
        }
    }

    pub(super) fn settings_wheel(&mut self, delta: i16) -> Result<()> {
        let (w, h, s) = self.overlay_size();
        let d = display::opts();
        let ctx = self.settings_context();
        let layout = settings_panel::build_layout(w, h, s, self.settings_tab, &d, &ctx);
        let step = -(f32::from(delta) / 120.0 * 48.0 * s);
        let next = (self.settings_scroll + step).clamp(0.0, layout.max_scroll);
        if (next - self.settings_scroll).abs() > 0.1 {
            self.settings_scroll = next;
            self.settings_hot = None;
            self.dirty_chrome = true;
            self.request_frame();
        }
        Ok(())
    }

    /// Keys for the card. `None` = not handled here.
    pub(super) fn settings_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool) -> Option<Result<bool>> {
        if self.settings_open && self.recording_hotkey {
            if vk == VK_ESCAPE {
                self.recording_hotkey = false;
                self.hotkey_msg = None;
                self.dirty_chrome = true;
                return Some(self.request_frame_ok().map(|()| true));
            }
            if vk == VK_BACK {
                self.apply_hotkey_spec(luna_core::hotkey::HotkeySpec::default());
                return Some(self.request_frame_ok().map(|()| true));
            }
            let current = luna_core::hotkey::HotkeySpec::parse(&self.prefs.launcher_hotkey)
                .unwrap_or_default();
            match launcher_ctl::capture_hotkey_event(
                self.hwnd,
                vk,
                display::opts().launcher_global_hotkey,
                current,
            ) {
                Ok(spec) => self.apply_hotkey_spec(spec),
                Err("") => return Some(Ok(true)),
                Err(msg) => {
                    self.hotkey_msg = Some(crate::i18n::ts(msg).to_owned());
                    self.dirty_chrome = true;
                }
            }
            return Some(self.request_frame_ok().map(|()| true));
        }
        let comma = ctrl && vk.0 == VK_COMMA;
        if !self.settings_open && !comma {
            return None;
        }
        if comma || vk == VK_ESCAPE {
            self.toggle_settings();
            return Some(self.request_frame_ok().map(|()| true));
        }
        // Everything else is swallowed while the card is open.
        Some(Ok(true))
    }

    pub(super) fn apply_hotkey_spec(&mut self, spec: luna_core::hotkey::HotkeySpec) {
        let formatted = spec.format();
        if let Err(e) = self
            .prefs
            .update(|s| s.set(luna_core::hotkey::HOTKEY_SETTING_KEY, &formatted))
        {
            self.hotkey_msg = Some(e.message().to_owned());
        } else {
            self.hotkey_msg = spec.warning().map(|w| crate::i18n::ts(w).to_owned());
        }
        self.recording_hotkey = false;
        launcher_ctl::sync_global_hotkey(self.hwnd, display::opts().launcher_global_hotkey, spec);
        self.dirty_chrome = true;
    }

    pub(super) fn settings_click(&mut self, x: f32, y: f32) -> Result<()> {
        let (w, h, s) = self.overlay_size();
        let d = display::opts();
        let ctx = self.settings_context();
        match settings_panel::hit(w, h, s, self.settings_tab, &d, &ctx, (x, y)) {
            Some(Choice::Close) => self.toggle_settings(),
            Some(Choice::Tab(t)) => {
                if t != self.settings_tab {
                    let old_i = crate::settings_panel::TABS
                        .iter()
                        .position(|&x| x == self.settings_tab)
                        .unwrap_or(0);
                    let new_i = crate::settings_panel::TABS
                        .iter()
                        .position(|&x| x == t)
                        .unwrap_or(0);
                    let dir = if new_i > old_i { 1.0 } else { -1.0 };
                    self.settings_tab = t;
                    self.settings_scroll = 0.0;
                    self.settings_hot = None;
                    self.recording_hotkey = false;
                    self.hotkey_msg = None;
                    if luna_ui::motion::enabled() {
                        self.motion.settings_tab_slide = dir * 24.0 * s;
                        let cy = self.settings_tab_center_y(t);
                        self.motion.settings_nav_y.set_target(cy);
                        self.last_tick = None;
                    }
                    self.dirty_chrome = true;
                }
            }
            Some(choice) => {
                return self.apply_choice(choice);
            }
            None => return Ok(()),
        }
        self.request_frame_ok()
    }

    pub(super) fn settings_hover(&mut self, x: f32, y: f32) -> Result<()> {
        let (w, h, s) = self.overlay_size();
        let (cx0, cy0, cx1, cy1) = settings_panel::card_rect(w, h, s);
        let inside = x >= cx0 && x < cx1 && y >= cy0 && y < cy1;
        let d = display::opts();
        let ctx = self.settings_context();
        let hot =
            settings_panel::hit(w, h, s, self.settings_tab, &d, &ctx, (x, y)).filter(|_| inside);
        if hot != self.settings_hot {
            self.settings_hot = hot;
            self.dirty_chrome = true;
            self.request_frame();
        }
        Ok(())
    }

    pub(super) fn overlay_size(&self) -> (f32, f32, f32) {
        (
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
        )
    }

    pub(super) fn capture_density_snapshot(&self) -> DensitySnapshot {
        let offset = self.vp.offset;
        let row_h = self.vp.row_h;
        let view_h = self.vp.height;
        let focus_vrow = self.sel.focus.and_then(|i| self.row_of(i));
        let focus_was_visible = focus_vrow.is_some_and(|r| {
            let rel_y = r as f32 * row_h - offset;
            rel_y + row_h > 0.0 && rel_y < view_h
        });
        DensitySnapshot {
            offset,
            row_h,
            view_h,
            focus_vrow,
            focus_was_visible,
        }
    }

    pub(super) fn apply_density_change(
        &mut self,
        old_density: display::Density,
        new_density: display::Density,
        snap: DensitySnapshot,
    ) -> Result<()> {
        let old_m_row_h = crate::layout::row_height_px(old_density, self.scene.scale);
        let new_m_row_h = crate::layout::row_height_px(new_density, self.scene.scale);
        self.relayout()?;
        let new_row_h = self.row_height();
        self.vp.row_h = new_row_h;
        self.vp.count = self.virtual_rows();
        let next = crate::layout::preserved_scroll_offset(
            snap.offset,
            snap.row_h,
            new_row_h,
            snap.view_h,
            snap.focus_vrow,
        );
        self.vp.jump_to(next);
        if snap.focus_was_visible {
            if let Some(r) = snap.focus_vrow {
                self.vp.ensure_visible(r);
                self.vp.jump_to(self.vp.target);
            }
        }
        let list_h = self.scene.list_height();
        for col in &mut self.view2.miller.cols {
            let target = crate::layout::preserved_scroll_offset(
                col.scroll,
                old_m_row_h,
                new_m_row_h,
                snap.view_h,
                col.selected,
            );
            let max_s = (col.model.entries.len() as f32 * new_m_row_h - list_h).max(0.0);
            col.scroll = target.clamp(0.0, max_s);
        }
        self.sync_sidebar_spring();
        if self.motion.sidebar_y.initialized {
            self.motion.sidebar_y.snap(self.motion.sidebar_y.target);
        }
        Ok(())
    }

    /// Refreshes OS-backed integration flags (`default_fm`, `installed`, `autostart`).
    pub(super) fn refresh_system_display_opts(&self) -> bool {
        let mut d = display::opts();
        let old = (d.default_fm, d.installed, d.autostart);
        d.default_fm = super::system_ctl::default_fm_on();
        d.installed = super::system_ctl::installed_here();
        d.autostart = super::system_ctl::autostart_on();
        display::set(d);
        old != (d.default_fm, d.installed, d.autostart)
    }

    /// Draws whichever overlay is open (or hides it).
    pub(super) fn paint_overlay(&mut self) -> Result<()> {
        if self.settings_open && self.refresh_system_display_opts() {
            // System state can change outside Luna; keep spring targets in sync.
            self.sync_settings_springs(false);
        }
        if self.paint_confirm()?
            || self.paint_conflict()?
            || self.paint_text_prompt()?
            || self.paint_tool_overlay()?
        {
            return Ok(());
        }
        if self.paint_launcher()? {
            return Ok(());
        }
        if self.settings_open {
            let (d, tab, hot) = (display::opts(), self.settings_tab, self.settings_hot);
            let ctx = self.settings_context();
            let anim = self.settings_anim_snapshot();
            let paint = |p: &mut luna_ui::Painter, w: f32, h: f32| {
                settings_panel::paint_animated(p, w, h, tab, &d, &ctx, hot, &anim);
            };
            return self
                .scene
                .paint_overlay(&self.gpu, &self.fonts, Some(&paint));
        }
        if self.shortcuts_open {
            let paint = |p: &mut luna_ui::Painter, w: f32, h: f32| crate::shortcuts::paint(p, w, h);
            return self
                .scene
                .paint_overlay(&self.gpu, &self.fonts, Some(&paint));
        }
        self.scene.paint_overlay(&self.gpu, &self.fonts, None)
    }
}

pub(super) struct DensitySnapshot {
    pub(super) offset: f32,
    pub(super) row_h: f32,
    pub(super) view_h: f32,
    pub(super) focus_vrow: Option<usize>,
    pub(super) focus_was_visible: bool,
}

/// Startup: display preferences and theme from the settings file.
pub(super) fn apply_loaded(d: Display) {
    display::set(d);
    palette::set_mode(d.theme);
    palette::set_effects(d.visual_effects);
    luna_ui::viewport::set_smooth_scroll(d.smooth_scroll);
    luna_ui::motion::set_enabled(!d.reduce_motion);
    crate::i18n::set_lang(d.lang);
}
