//! Main window initialization and folder/virtual navigation.

use super::*;

/// Early startup handles and CLI launch target handed from `main()` into [`App::new`].
pub struct LaunchArgs {
    pub start: String,
    pub cli_explicit: bool,
    pub at: Option<(i32, i32)>,
    pub open_launcher: bool,
    pub select: Option<String>,
    pub d3d_job: Option<std::thread::JoinHandle<Result<luna_render::PendingD3d>>>,
    pub icon_job: Option<crate::icons::PendingIcons>,
}

impl App {
    pub fn new(hwnd: HWND, dpi: u32, launch: LaunchArgs) -> Result<Self> {
        let _span = crate::bench_span("app_new");
        let prefs = {
            let _s = crate::bench_span("prefs_load");
            prefs_ctl::Prefs::load()
        };
        let scale = dpi as f32 / 96.0;
        let (session, initial_rect) = session_ctl::load_session_and_placement(launch.at, scale);
        let d3d_job = launch.d3d_job;
        let icon_job = launch.icon_job;
        let gpu = {
            let _s = crate::bench_span("gpu_new");
            match d3d_job {
                Some(job) => match job.join() {
                    Ok(Ok(pending)) => GpuDevice::from_pending(pending)?,
                    Ok(Err(e)) => return Err(e),
                    Err(_) => GpuDevice::new()?,
                },
                None => GpuDevice::new()?,
            }
        };
        crate::bench_note("gpu_adapter", &gpu.adapter_name);
        let scene = {
            let _s = crate::bench_span("scene_new");
            Scene::new(&gpu, hwnd)?
        };
        let fonts = {
            let _s = crate::bench_span("fonts_new");
            Fonts::new(&gpu.dwrite, scale)?
        };
        let icons = IconCache::from_pending(icon_job.unwrap_or_else(crate::icons::spawn_early));
        let (ops_tx, ops_rx) = channel();
        let (recent_tx, recent_rx) = channel();
        let (preview_tx, preview_rx) = channel();
        let (update_tx, update_rx) = channel();
        let session_sync = session_ctl::SessionSync::new();
        // SAFETY: Registers main window for live Windows Battery Saver transitions.
        let power_notify = unsafe {
            use windows::Win32::System::Power::RegisterPowerSettingNotification;
            use windows::Win32::System::SystemServices::GUID_POWER_SAVING_STATUS;
            use windows::Win32::UI::WindowsAndMessaging::REGISTER_NOTIFICATION_FLAGS;
            RegisterPowerSettingNotification(
                windows::Win32::Foundation::HANDLE(hwnd.0),
                &GUID_POWER_SAVING_STATUS,
                REGISTER_NOTIFICATION_FLAGS(0),
            )
            .ok()
        };
        let places = {
            let _s = crate::bench_span("places_known");
            places::known_folders()
        };
        let drives = {
            let _s = crate::bench_span("places_drives");
            places::drives()
        };
        let mut app = Self {
            hwnd,
            gpu,
            scene,
            fonts,
            icons,
            vp: Viewport::new(row_height_px(crate::display::opts().density, scale), 0, 1.0),
            model: DirModel::new(),
            history: History::default(),
            sel: Selection::default(),
            hover: None,
            drag_grab: None,
            drag: dnd_ctl::DragState::default(),
            edit: edit_ctl::EditState::default(),
            watch: watch_ctl::Watching::new(),
            prefs,
            folder_prefs: folder_prefs::FolderPrefs::load_default(),
            thumbs: thumb_ctl::Thumbs::new(hwnd),
            col_drag: None,
            tab_drag: None,
            menu: None,
            undo_stack: undo_ctl::UndoStack::default(),
            rubber: None,
            launcher: None,
            update_ready: None,
            update_quiet: false,
            update_tx,
            update_rx,
            last_tick: None,
            nav_hold: None,
            typed: String::new(),
            typed_at: Instant::now(),
            last_ctrl_tap: None,
            ctrl_alone: false,
            dirty_list: true,
            dirty_chrome: true,
            dirty_toolbar: false,
            dirty_header: false,
            dirty_status: false,
            dirty_preview: false,
            dirty_tabs: false,
            first_frame_done: false,
            initial_icons_waited: false,
            icon_repaint: None,
            open_launcher_arg: launch.open_launcher,
            shortcuts_open: false,
            settings_open: false,
            settings_tab: crate::settings_panel::SettingsTab::default(),
            settings_scroll: 0.0,
            settings_hot: None,
            recording_hotkey: false,
            hotkey_msg: None,
            split_other: None,
            header_focus: true,
            tabs: vec![None],
            active_tab: 0,
            closed: Vec::new(),
            tab_hot: None,
            titlebar: titlebar::TitlebarState::default(),
            preview_open: false,
            preview_hot: false,
            preview_close_hot: false,
            split_hot: false,
            preview: luna_core::preview::Preview::None,
            preview_for: None,
            preview_gen: 0,
            preview_cancel: None,
            preview_tx,
            preview_rx,
            search_active: false,
            view: crate::display::opts().view,
            status_hot: None,
            hot: paint::Hot::default(),
            header_hot: None,
            recent: Vec::new(),
            recent_tx,
            recent_rx,
            places,
            drives,
            side_items: Vec::new(),
            side_hover: None,
            side_scroll: 0.0,
            side_drag: None,
            home_cards: Vec::new(),
            home_sections: Vec::new(),
            home_hover: None,
            recycle: recycle_ctl::RecycleState::new(),
            mtp: mtp_ctl::MtpState::new(),
            view2: view2::View2State::new(),
            motion: motion_ctl::MotionState::default(),
            uia: uia::UiaTracker::default(),
            ops_tx,
            ops_rx,
            restore: None,
            initial_rect,
            session_sync,
            power_notify,
            flash: None,
        };
        {
            let _s = crate::bench_span("apply_theme");
            app.apply_theme();
        }
        tab_drag::place_window(hwnd, launch.at, scale);
        {
            let _s = crate::bench_span("navigate_init");
            app.apply_startup(
                &LaunchArgs {
                    start: launch.start,
                    cli_explicit: launch.cli_explicit,
                    at: launch.at,
                    open_launcher: launch.open_launcher,
                    select: launch.select,
                    d3d_job: None,
                    icon_job: None,
                },
                &session,
            );
        }
        Ok(app)
    }

    /// Runs deferred post-first-frame setup in short chained steps (`WM_POST_FIRST_FRAME` `wparam`)
    /// so user input messages can interleave cleanly between steps.
    pub(super) fn on_post_first_frame(&mut self, step: usize) -> Result<()> {
        let hwnd = self.hwnd;
        let post_next = |next: usize| {
            // SAFETY: Queues the next lightweight post-first-frame step on our UI window.
            let _ =
                unsafe { PostMessageW(Some(hwnd), WM_POST_FIRST_FRAME, WPARAM(next), LPARAM(0)) };
        };
        match step {
            0 => {
                {
                    let _s = crate::bench_span("post_drop_target");
                    self.register_drop_target();
                }
                post_next(1);
            }
            1 => {
                {
                    let _s = crate::bench_span("post_hotkey");
                    launcher_ctl::register_hotkey(self.hwnd);
                }
                {
                    let _s = crate::bench_span("post_auto_update");
                    self.auto_check_updates();
                }
                {
                    let _s = crate::bench_span("post_search_index");
                    self.init_search_index();
                }
                {
                    let _s = crate::bench_span("post_resident");
                    system_ctl::ensure_resident_running();
                }
                {
                    let _s = crate::bench_span("post_load_recent");
                    self.load_recent();
                    self.check_pin_availability();
                    self.mtp_refresh_devices();
                }
                if self.open_launcher_arg {
                    let _ = self.open_launcher();
                } else {
                    let _s = crate::bench_span("post_missing_helpers");
                    self.check_missing_helpers(false);
                }
                post_next(2);
            }
            _ => {
                {
                    let _s = crate::bench_span("post_enable_shell");
                    self.icons.attach_hwnd(self.hwnd.0 as usize);
                    self.icons.flush_requests();
                }
                crate::bench_mark("post_first_frame_done");
            }
        }
        Ok(())
    }

    /// Applies shell icon bitmaps decoded by the background worker in small slices so each
    /// message turn stays responsive for user input.
    pub(super) fn on_icons_ready(&mut self, cont: bool) -> Result<()> {
        if self.nav_hold.is_some() {
            self.icons.drain_ready();
            return self.render();
        }
        let _s = crate::bench_span("post_icons_render");
        let got_new = self.icons.drain_ready();
        if !got_new && !cont {
            return Ok(());
        }
        if self.is_home() {
            if got_new {
                self.dirty_header = true;
            }
        } else if self.is_columns_view() {
            if got_new {
                self.dirty_list = true;
            }
        } else {
            let valid = self.scene.valid_rows();
            let range = if got_new {
                valid
            } else if let Some(rest) = self.icon_repaint.take() {
                rest.start.max(valid.start)..rest.end.min(valid.end)
            } else {
                0..0
            };
            const BATCH: usize = 8;
            if !range.is_empty() {
                let mid = (range.start + BATCH).min(range.end);
                self.repaint_row_range(range.start..mid)?;
                if mid < range.end {
                    self.icon_repaint = Some(mid..range.end);
                    // SAFETY: Queues remaining icon-row repaint slice so input can interleave.
                    let _ = unsafe {
                        PostMessageW(
                            Some(self.hwnd),
                            crate::icons::WM_ICONS_READY,
                            WPARAM(1),
                            LPARAM(0),
                        )
                    };
                }
            }
        }
        if got_new && self.preview_open {
            self.dirty_preview = true;
        }
        self.render()?;
        if self.icon_repaint.is_none() {
            crate::bench_mark("icons_ready");
        }
        Ok(())
    }

    pub(super) fn navigate(&mut self, target: String, record: bool) {
        if record && !self.model.path.is_empty() && self.model.path != target {
            self.history.visit(self.model.path.clone());
        }
        self.view2.dirsize.cancel_all();
        self.view2.groups = None;
        self.view2.tags.entry_tags.clear();
        let d = crate::display::opts();
        let special_target = target == HOME
            || target == crate::recycle::RECYCLE_BIN
            || target.starts_with(luna_core::tags::TAG_PREFIX)
            || luna_core::shell_ns::is_shell_ns(&target);
        if !special_target {
            let pref = self.folder_prefs.get(&target);
            if d.per_folder_sort {
                if let Some((sort, desc)) = pref.and_then(|p| p.sort) {
                    self.model.sort = sort;
                    self.model.descending = desc;
                } else {
                    self.model.sort = luna_core::sort::SortKey::Name;
                    self.model.descending = false;
                }
                self.view2.group_by = pref
                    .and_then(|p| p.group_by)
                    .unwrap_or(luna_core::group::GroupBy::None);
            }
            if d.per_folder_view {
                if let Some(v) = pref.and_then(|p| p.view) {
                    self.view = v;
                } else if self.first_frame_done {
                    self.view = d.view;
                }
            }
        }
        let _ = self.dismiss_tag_popup();
        let hwnd = self.hwnd.0 as usize;
        if target == HOME {
            self.view2.miller.clear();
            self.model.show_home(HOME);
            self.rebuild_sidebar();
            self.load_recent();
        } else if target == crate::recycle::RECYCLE_BIN {
            self.view2.miller.clear();
            self.open_recycle(false);
        } else if let Some(tag_id) = target
            .strip_prefix(luna_core::tags::TAG_PREFIX)
            .map(str::to_owned)
        {
            self.view2.miller.clear();
            self.open_tag_view(&tag_id);
        } else {
            self.hold_frame_for_listing();
            self.model.open(target, move || {
                // SAFETY: Posting to our window from a worker; a destroyed window just drops it.
                let _ = unsafe {
                    PostMessageW(
                        Some(HWND(hwnd as *mut c_void)),
                        WM_LISTING,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            });
            self.sync_miller_to_current();
        }
        self.sel.reset(0);
        self.preview_for = None;
        self.preview = luna_core::preview::Preview::None;
        self.dirty_preview = true;
        self.search_active = false;
        self.flash = None;
        self.restore = None;
        self.hover = None;
        self.edit.reset();
        self.clear_thumb_queue();
        self.icon_repaint = None;
        self.vp.count = 0;
        self.vp.jump_to(0.0);
        self.dirty_list = true;
        self.dirty_chrome = true;
        // Errors here only affect layout; the next resize retries.
        let _ = self.apply_preview_layout();
        self.save_session();
    }
}
