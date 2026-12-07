//! `HostApp` implementation: window messages routed to the app.

use super::*;

/// Longer gaps between frames mean the animation was idle, not that a frame took that long.
impl HostApp for App {
    fn wants_frames(&self) -> bool {
        self.vp.is_animating() || self.motion_active() || self.view2.miller.scroll_dirty
    }

    fn initial_placement(&self) -> Option<(i32, i32, i32, i32, bool)> {
        self.initial_rect
    }

    fn tick(&mut self) -> Result<()> {
        self.tick_frame()
    }

    fn resize(&mut self, width: u32, height: u32, scale: f32) -> Result<()> {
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
        self.vp.height = self.scene.list_height();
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
        if msg == windows::Win32::UI::WindowsAndMessaging::WM_GETOBJECT {
            return self.uia_wm_getobject(hwnd, wparam, lparam);
        }
        self.titlebar_raw_message(hwnd, msg, wparam, lparam)
    }

    fn message(&mut self, _hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Result<bool> {
        let (x, y) = mouse_point(lparam);
        match msg {
            WM_SETTINGCHANGE => {
                // Light/dark app mode or accent colour changed in Windows Settings.
                palette::refresh();
                self.apply_theme();
                self.render()?;
                self.refresh_other_pane()?;
                return Ok(false);
            }
            WM_DEVICECHANGE => {
                // Drive plugged/unplugged or media changed: refresh This PC & MTP devices.
                self.drives = places::drives();
                self.mtp_refresh_devices();
                self.rebuild_sidebar();
                self.paint_sidebar()?;
                self.render()?;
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
                self.render()?;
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
                        self.sel.reset(self.model.entries.len());
                        if self.restore.is_none() {
                            self.restore = pre_sel;
                        }
                        self.apply_restore();
                        let _s = crate::bench_span("listing_after_ready");
                        self.after_entries_ready();
                        self.update_preview();
                    }
                    self.dirty_list = true;
                    self.dirty_chrome = true;
                    {
                        let _s = crate::bench_span("listing_render");
                        self.render()?;
                    }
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
            WM_MOUSEWHEEL => {
                // Wheel coordinates are on screen: scroll the pane under the pointer (it takes
                // focus), and ignore the sidebar.
                let mut pt = POINT {
                    x: x as i32,
                    y: y as i32,
                };
                // SAFETY: Converting a local point for our own window.
                let _ = unsafe { ScreenToClient(self.hwnd, &raw mut pt) };
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                if self.settings_open {
                    self.settings_wheel(delta)?;
                    return Ok(true);
                }
                if pt.x < self.scene.sidebar_w as i32 {
                    let step = f32::from(delta) / 120.0 * WHEEL_ROWS * 32.0 * self.scene.scale;
                    self.side_scroll -= step;
                    self.rebuild_sidebar();
                    self.side_hover = None;
                    self.paint_sidebar()?;
                    self.render()?;
                    return Ok(true);
                }
                self.focus_pane_at(pt.x as f32, pt.y as f32)?;
                // SAFETY: Reads synchronous modifier state on UI thread alongside the message key-state bit.
                let ctrl = (wparam.0 & MK_CONTROL) != 0
                    || unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } < 0;
                if ctrl
                    && self.view == crate::layout::View::Grid
                    && !self.is_home()
                    && !self.is_recycle()
                {
                    let cur = crate::display::opts().thumb_size as i32;
                    let step = i32::from(delta) / 120 * 16;
                    let next = (cur + step).clamp(
                        i32::from(crate::grid::MIN_THUMB_DIP),
                        i32::from(crate::grid::MAX_THUMB_DIP),
                    ) as u16;
                    self.set_thumb_size(next, true)?;
                    return Ok(true);
                }
                if self.miller_wheel(pt.x as f32 - self.scene.list_x() as f32, delta)? {
                    return Ok(true);
                }
                self.start_animation();
                self.vp
                    .scroll_by(-f32::from(delta) / 120.0 * WHEEL_ROWS * self.vp.row_h);
            }
            WM_KEYDOWN => {
                let vk = VIRTUAL_KEY(wparam.0 as u16);
                let is_ctrl = vk == VK_CONTROL
                    || vk == windows::Win32::UI::Input::KeyboardAndMouse::VK_LCONTROL
                    || vk == windows::Win32::UI::Input::KeyboardAndMouse::VK_RCONTROL;
                if is_ctrl {
                    let repeat = (lparam.0 & (1 << 30)) != 0;
                    // SAFETY: Reads synchronous modifier state to ensure Ctrl is pressed alone.
                    let other_mod = unsafe {
                        GetKeyState(i32::from(VK_SHIFT.0)) < 0
                            || GetKeyState(i32::from(
                                windows::Win32::UI::Input::KeyboardAndMouse::VK_MENU.0,
                            )) < 0
                    };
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
                let is_ctrl = vk == VK_CONTROL
                    || vk == windows::Win32::UI::Input::KeyboardAndMouse::VK_LCONTROL
                    || vk == windows::Win32::UI::Input::KeyboardAndMouse::VK_RCONTROL;
                if is_ctrl && self.ctrl_alone {
                    self.ctrl_alone = false;
                    let quick = self
                        .last_ctrl_tap
                        .take()
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(400));
                    if quick && !self.overlay_open() && !self.edit.is_active() && !self.is_home() {
                        self.focus_search(true);
                        self.render()?;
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
            WM_MOUSEMOVE if self.settings_open => self.settings_hover(x, y)?,
            WM_MOUSEMOVE
                if self.menu_hover(x, y)?
                    || self.launcher_hover(x, y)?
                    || self.tag_popup_hover(x, y)? => {}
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
            crate::quicklook::WM_QL_NAV => self.on_quicklook_nav(wparam.0)?,
            WM_MOUSEMOVE => {
                if self.on_caption_move(x, y) {
                    return Ok(true);
                }
                if self.view2.slider_drag {
                    let lx = x - self.scene.sidebar_w as f32;
                    let px = self.slider_size_at(lx);
                    self.set_thumb_size(px, false)?;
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
                self.render()?;
            }
            WM_RECENT => {
                if let Some(items) = self.recent_rx.try_iter().last() {
                    self.recent = items;
                    self.rebuild_sidebar();
                    self.dirty_chrome = true;
                    self.render()?;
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
                self.save_session();
                return Ok(false);
            }
            windows::Win32::UI::WindowsAndMessaging::WM_CLOSE => {
                self.flush_session_sync();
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
            WM_TIMER if wparam.0 == rubber::RUBBER_SCROLL_TIMER => self.on_rubber_timer()?,
            WM_TIMER if wparam.0 == quicklook_ctl::QUICKLOOK_TIMER => self.on_quicklook_timer(),
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                if self.titlebar.pressed.take().is_some() {
                    self.titlebar.hot = None;
                    self.dirty_tabs = true;
                    let _ = self.render();
                }
                self.cancel_rubber()?;
                self.drag.mtp_drag = None;
                return Ok(false);
            }
            WM_LBUTTONUP => {
                if self.end_caption_press(x, y) {
                    return Ok(true);
                }
                self.side_drag = None;
                if self.view2.slider_drag {
                    self.view2.slider_drag = false;
                    // SAFETY: Releasing mouse capture taken on slider drag start.
                    let _ = unsafe { ReleaseCapture() };
                    let cur = crate::display::opts().thumb_size;
                    self.set_thumb_size(cur, true)?;
                    return Ok(true);
                }
                if self.end_rubber()?
                    || self.end_field_drag()
                    || self.end_col_drag()?
                    || self.end_tab_drag()?
                {
                    return Ok(true);
                }
                self.release_row_at(x, y)?;
                if self.hot.pressed {
                    self.hot.pressed = false;
                    self.dirty_toolbar = true;
                    self.render()?;
                }
                if self.drag_grab.take().is_some() {
                    // SAFETY: Releasing the capture taken on mouse down.
                    let _ = unsafe { ReleaseCapture() };
                }
            }
            WM_MBUTTONUP => self.on_middle_click(x, y)?,
            WM_XBUTTONUP => {
                let which = ((wparam.0 >> 16) & 0xFFFF) as u16;
                self.press(if which == XBUTTON1 {
                    Button::Back
                } else {
                    Button::Forward
                });
                self.render()?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
