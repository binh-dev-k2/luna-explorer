//! `HostApp` implementation: window messages routed to the app.

use super::*;

/// Longer gaps between frames mean the animation was idle, not that a frame took that long.
impl HostApp for App {
    fn wants_frames(&self) -> bool {
        self.frame_dirty
            || !self.dirty_rows.is_empty()
            || self.dirty_list
            || self.dirty_chrome
            || self.dirty_toolbar
            || self.dirty_header
            || self.dirty_status
            || self.dirty_preview
            || self.dirty_tabs
            || self.vp.is_animating()
            || self.motion_active()
            || self.view2.miller.scroll_dirty
    }

    fn initial_placement(&self) -> Option<(i32, i32, i32, i32, bool)> {
        self.initial_rect
    }

    fn tick(&mut self) -> Result<()> {
        let _perf = crate::perf::busy_span();
        self.tick_frame()
    }

    fn resize(&mut self, width: u32, height: u32, scale: f32) -> Result<()> {
        let _perf = crate::perf::busy_span();
        if !self.in_sizemove {
            let _ = self.sync_monitor_gpu(false);
        }
        let dpi_changed = (scale - self.scene.scale).abs() > f32::EPSILON;
        let first = self.vp.offset / self.vp.row_h.max(1.0);
        if dpi_changed {
            self.fonts = Fonts::new(&self.gpu.dwrite, scale)?;
        }
        self.scene.layout(width, height, scale)?;
        if dpi_changed {
            self.vp.row_h = self.row_height();
            self.vp.jump_to(first * self.vp.row_h);
        }
        self.rebuild_sidebar();
        self.rebuild_groups();
        let old_h = self.vp.height;
        self.vp.height = self.scene.list_height();
        if old_h <= 0.0 && self.vp.height > 0.0 {
            if let Some(f) = self.sel.focus {
                if let Some(row) = self.row_of(f) {
                    self.vp.row_h = self.row_height();
                    self.vp.count = self.virtual_rows();
                    self.vp.center_on(row);
                }
            }
        }
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.render()?;
        self.refresh_other_pane()
    }

    fn raw_message(
        &mut self,
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        let _perf = crate::perf::busy_span();
        if msg == windows::Win32::UI::WindowsAndMessaging::WM_GETOBJECT {
            return self.uia_wm_getobject(hwnd, wparam, lparam);
        }
        if msg == windows::Win32::UI::WindowsAndMessaging::WM_COPYDATA {
            if let Some(r) = self.handle_copydata(lparam) {
                return Some(r);
            }
        }
        self.titlebar_raw_message(hwnd, msg, wparam, lparam)
    }

    fn message(&mut self, _hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Result<bool> {
        let _perf = crate::perf::busy_span();
        let (x, y) = mouse_point(lparam);
        match msg {
            WM_SETTINGCHANGE => {
                // Light/dark app mode or accent colour changed in Windows Settings.
                palette::refresh();
                self.apply_theme();
                self.request_frame();
                self.refresh_other_pane()?;
                return Ok(false);
            }
            WM_DEVICECHANGE => {
                self.drives = places::drives();
                self.mtp_refresh_devices();
                self.rebuild_sidebar();
                self.paint_sidebar()?;
                self.request_frame();
                return Ok(false);
            }
            windows::Win32::UI::WindowsAndMessaging::WM_DISPLAYCHANGE => {
                let _ = self.sync_monitor_gpu(true);
                return Ok(false);
            }
            windows::Win32::UI::WindowsAndMessaging::WM_WINDOWPOSCHANGED => {
                if !self.in_sizemove {
                    let _ = self.sync_monitor_gpu(false);
                }
                return Ok(false);
            }
            0x0231 => {
                // WM_ENTERSIZEMOVE: defer GPU switches until drag completes (WM_EXITSIZEMOVE).
                self.in_sizemove = true;
                return Ok(false);
            }
            windows::Win32::UI::WindowsAndMessaging::WM_POWERBROADCAST
                if wparam.0 as u32
                    == windows::Win32::UI::WindowsAndMessaging::PBT_POWERSETTINGCHANGE =>
            {
                if lparam.0 != 0 {
                    // SAFETY: Windows sends a valid `POWERBROADCAST_SETTING` pointer on `PBT_POWERSETTINGCHANGE`.
                    let st = unsafe {
                        &*(lparam.0 as *const windows::Win32::System::Power::POWERBROADCAST_SETTING)
                    };
                    if st.PowerSetting
                        == windows::Win32::System::SystemServices::GUID_POWER_SAVING_STATUS
                        && st.DataLength >= 1
                    {
                        self.on_power_saving_changed(st.Data[0] != 0)?;
                    }
                }
                return Ok(false);
            }
            WM_RBUTTONDOWN => self.on_right_down(x, y)?,
            WM_CONTEXTMENU => return self.on_context_menu(lparam),
            WM_OPDONE => {
                self.on_ops_done();
                self.request_frame();
            }
            conflict_ctl::WM_CONFLICT => self.on_conflict_request()?,
            WM_LISTING => {
                let _wl = crate::bench_span("listing_wm");
                let was_busy = self.model.is_busy();
                let pre_sel = (was_busy
                    && self.restore.is_none()
                    && (self.sel.count() > 0 || self.sel.focus.is_some()))
                .then(|| {
                    let (names, focus) = self.sel.snapshot_names(&self.model.entries);
                    Restore {
                        offset: self.vp.offset,
                        names,
                        focus,
                        reveal: false,
                    }
                });
                let drained = {
                    let _s = crate::bench_span("listing_drain");
                    self.model.drain()
                };
                if drained {
                    // Completing a listing re-sorts entries, so keep selection/focus by name.
                    let finished = was_busy && !self.model.is_busy();
                    if finished {
                        let _s = crate::bench_span("listing_after_ready");
                        self.after_entries_ready();
                        self.sel.reset(self.model.entries.len());
                        if self.restore.is_none() {
                            self.restore = pre_sel;
                        }
                        self.apply_restore();
                        self.update_preview();
                    }
                    self.dirty_list = true;
                    self.dirty_chrome = true;
                    self.request_frame();
                    if finished {
                        crate::bench_mark("listing_ready");
                        self.edit_after_listing()?;
                    }
                }
                let other_changed = self.split_other.as_mut().is_some_and(|o| o.drain());
                if other_changed {
                    self.refresh_other_pane()?;
                }
            }
            WM_MOUSEWHEEL => return self.on_mouse_wheel(x, y, wparam),
            WM_KEYDOWN => {
                let vk = VIRTUAL_KEY(wparam.0 as u16);
                if is_ctrl_key(vk) {
                    let repeat = (lparam.0 & (1 << 30)) != 0;
                    // SAFETY: Reads synchronous modifier state to ensure Ctrl is pressed alone.
                    let other_mod =
                        unsafe { GetKeyState(i32::from(VK_SHIFT.0)) < 0 || GetKeyState(0x12) < 0 };
                    if !repeat && !other_mod {
                        self.ctrl_alone = true;
                    } else if other_mod {
                        self.ctrl_alone = false;
                        self.last_ctrl_tap = None;
                    }
                    return Ok(false);
                }
                self.ctrl_alone = false;
                self.last_ctrl_tap = None;
                return self.on_key(vk, false);
            }
            windows::Win32::UI::WindowsAndMessaging::WM_KEYUP => {
                let vk = VIRTUAL_KEY(wparam.0 as u16);
                if is_ctrl_key(vk) && self.ctrl_alone {
                    self.ctrl_alone = false;
                    let quick = self
                        .last_ctrl_tap
                        .take()
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(400));
                    if quick && !self.overlay_open() && !self.edit.is_active() && !self.is_home() {
                        self.focus_search(true);
                        self.request_frame();
                        return Ok(true);
                    }
                    if !quick {
                        self.last_ctrl_tap = Some(Instant::now());
                    }
                } else {
                    self.ctrl_alone = false;
                }
                return Ok(false);
            }
            WM_SYSKEYDOWN => return self.on_key(VIRTUAL_KEY(wparam.0 as u16), true),
            WM_CHAR => return self.on_char(char::from_u32(wparam.0 as u32).unwrap_or('\0')),
            WM_MOUSEMOVE if self.confirm_open() => self.confirm_hover(x, y)?,
            WM_MOUSEMOVE if self.conflict_open() => self.conflict_hover(x, y)?,
            WM_MOUSEMOVE if self.prompt_open() => {
                let _ = self.prompt_hover(x, y);
            }
            WM_MOUSEMOVE if self.tool_open() => self.tool_hover(x, y)?,
            WM_MOUSEMOVE if self.settings_open => self.settings_hover(x, y)?,
            WM_MOUSEMOVE
                if self.menu_hover(x, y)?
                    || self.launcher_hover(x, y)?
                    || self.tag_popup_hover(x, y)?
                    || self.filter_popup_hover(x, y)?
                    || self.tasks_hover(x, y)? => {}
            launcher_ctl::WM_HOTKEY | launcher_ctl::WM_WAKE_LAUNCHER => self.on_hotkey()?,
            index_ctl::WM_INDEX => self.on_index_ready()?,
            prefs_ctl::WM_PIN_STATUS => self.on_pin_status()?,
            mtp_ctl::WM_MTP_DEVICES => self.on_mtp_devices()?,
            mtp_ctl::WM_MTP_PROGRESS => self.on_mtp_progress()?,
            mtp_ctl::WM_MTP_OPEN_READY => self.on_mtp_open_ready()?,
            session_ctl::WM_SESSION_PRUNE => self.on_session_prune()?,
            system_ctl::WM_UPDATE => self.on_update()?,
            recycle_ctl::WM_RECYCLE_LOADED => self.on_recycle_loaded()?,
            recycle_ctl::WM_RECYCLE_CHANGED => self.on_recycle_changed(),
            dirsize_ctl::WM_DIRSIZE => self.on_dirsize()?,
            miller_ctl::WM_MILLER => self.on_miller_listing()?,
            git_ctl::WM_GIT_READY => self.on_git_ready()?,
            drive_ctl::WM_DRIVE_INFO => self.on_drive_info_ready()?,
            drive_ctl::WM_DRIVE_OP => self.on_drive_op_done()?,
            folder_err_view::WM_FOLDER_REASON => self.on_folder_reason()?,
            tasks_ctl::WM_TASK_UPDATE => self.on_task_update()?,
            tool_ctl::WM_DUP_DONE => self.on_dup_scan_done()?,
            bench_ctl::WM_BENCH_DONE => {
                if self.view2.bench.drain() {
                    self.dirty_chrome = true;
                    self.request_frame();
                }
            }
            crate::quicklook::WM_QL_NAV => self.on_quicklook_nav(wparam.0)?,
            WM_MOUSEMOVE => {
                if self.view2.split_drag {
                    self.drag_split_to(x, false)?;
                    return Ok(true);
                }
                if self.on_caption_move(x, y) {
                    return Ok(true);
                }
                if self.view2.slider_drag {
                    let lx = x - self.scene.sidebar_w as f32;
                    let px = self.slider_size_at(lx);
                    self.set_thumb_size(px, false)?;
                    return Ok(true);
                }
                if self.preview_move(x, y) {
                    return Ok(true);
                }
                self.suggest_hover(x, y)?;
                if !self.rubber_to(x, y)?
                    && !self.drag_pin(x, y)?
                    && !self.field_drag(x)?
                    && !self.col_drag_to(x)?
                    && !self.tab_drag_to(x, y)?
                {
                    self.col_hover(x, y);
                    self.on_mouse_move(x, y)?;
                }
            }
            thumb_ctl::WM_THUMBS => self.on_thumbs()?,
            WM_MOUSELEAVE => self.on_mouse_move(-1.0, -1.0)?,
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.on_left_down(x, y, msg == WM_LBUTTONDBLCLK, wparam.0)?;
            }
            WM_PREVIEW => {
                self.on_preview_loaded();
                self.request_frame();
            }
            WM_RECENT => {
                if let Some(items) = self.recent_rx.try_iter().last() {
                    self.recent = items;
                    self.rebuild_sidebar();
                    self.dirty_chrome = true;
                    self.request_frame();
                }
            }
            watch_ctl::WM_DIRCHANGED => self.on_dir_changed(),
            WM_POST_FIRST_FRAME => self.on_post_first_frame(wparam.0)?,
            crate::icons::WM_ICONS_READY => self.on_icons_ready(wparam.0 != 0)?,
            uia::WM_UIA_CMD => self.drain_uia_commands()?,
            windows::Win32::UI::WindowsAndMessaging::WM_MOVE => {
                self.sync_uia();
                return Ok(false);
            }
            windows::Win32::UI::WindowsAndMessaging::WM_EXITSIZEMOVE => {
                self.in_sizemove = false;
                let _ = self.sync_monitor_gpu(false);
                self.save_session();
                return Ok(false);
            }
            windows::Win32::UI::WindowsAndMessaging::WM_CLOSE => {
                crate::perf::flush_if_due(true);
                self.flush_session_sync();
                return Ok(false);
            }
            WM_TIMER if wparam.0 == 99 => {
                crate::perf::flush_if_due(false);
                let _ = self.check_gpu_health();
                return Ok(false);
            }
            WM_TIMER if wparam.0 == session_ctl::SESSION_SAVE_TIMER => {
                self.on_session_save_timer();
            }
            dnd_ctl::WM_DROPQUERY => self.on_drop_query(lparam)?,
            dnd_ctl::WM_DROPPED => self.on_dropped(true)?,
            dnd_ctl::WM_PINDROP => self.on_pin_drop()?,
            WM_TIMER if wparam.0 == dnd_ctl::DROP_REFRESH_TIMER => self.on_dropped(false)?,
            WM_TIMER if wparam.0 == nav_hold::NAV_HOLD_TIMER => self.on_nav_hold_timer()?,
            WM_TIMER if wparam.0 == scroll_pace::THUMB_SETTLE_TIMER => {
                self.on_thumb_settle_timer()?;
            }
            WM_TIMER if wparam.0 == rubber::RUBBER_SCROLL_TIMER => self.on_rubber_timer()?,
            WM_TIMER if wparam.0 == quicklook_ctl::QUICKLOOK_TIMER => self.on_quicklook_timer(),
            WM_TIMER if wparam.0 == crate::preview_media_ctl::MEDIA_TIMER_ID => {
                self.on_media_timer();
                return Ok(true);
            }
            WM_TIMER if wparam.0 == git_ctl::GIT_DEBOUNCE_TIMER => self.on_git_debounce_timer(),
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                if self.titlebar.pressed.take().is_some() {
                    self.titlebar.hot = None;
                    self.dirty_tabs = true;
                    self.request_frame();
                }
                self.cancel_rubber()?;
                self.drag.mtp_drag = None;
                return Ok(false);
            }
            WM_LBUTTONUP => self.on_lbutton_up(x, y)?,
            WM_MBUTTONUP => self.on_middle_click(x, y)?,
            WM_XBUTTONUP => {
                let which = ((wparam.0 >> 16) & 0xFFFF) as u16;
                self.press(if which == XBUTTON1 {
                    Button::Back
                } else {
                    Button::Forward
                });
                self.request_frame();
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

fn is_ctrl_key(vk: VIRTUAL_KEY) -> bool {
    vk == VK_CONTROL
        || vk == windows::Win32::UI::Input::KeyboardAndMouse::VK_LCONTROL
        || vk == windows::Win32::UI::Input::KeyboardAndMouse::VK_RCONTROL
}
