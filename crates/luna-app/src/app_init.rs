//! Main window initialization and folder/virtual navigation.

use super::*;

impl App {
    pub fn new(
        hwnd: HWND,
        dpi: u32,
        start: String,
        at: Option<(i32, i32)>,
        open_launcher: bool,
        select: Option<String>,
    ) -> Result<Self> {
        let prefs = prefs_ctl::Prefs::load();
        let gpu = GpuDevice::new()?;
        let scene = Scene::new(&gpu, hwnd)?;
        let scale = dpi as f32 / 96.0;
        let fonts = Fonts::new(&gpu.dwrite, scale)?;
        let (ops_tx, ops_rx) = channel();
        let (recent_tx, recent_rx) = channel();
        let (preview_tx, preview_rx) = channel();
        let (update_tx, update_rx) = channel();
        let mut app = Self {
            hwnd,
            gpu,
            scene,
            fonts,
            icons: IconCache::new()?,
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
            dirty_list: true,
            dirty_chrome: true,
            dirty_toolbar: false,
            dirty_header: false,
            dirty_status: false,
            dirty_preview: false,
            dirty_tabs: false,
            shortcuts_open: false,
            settings_open: false,
            settings_tab: crate::settings_panel::SettingsTab::default(),
            settings_hot: None,
            split_other: None,
            header_focus: true,
            tabs: vec![None],
            active_tab: 0,
            closed: Vec::new(),
            tab_hot: None,
            titlebar: titlebar::TitlebarState::default(),
            preview_open: false,
            preview_hot: false,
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
            places: places::known_folders(),
            drives: places::drives(),
            side_items: Vec::new(),
            side_hover: None,
            side_scroll: 0.0,
            side_drag: None,
            home_cards: Vec::new(),
            home_sections: Vec::new(),
            home_hover: None,
            recycle: recycle_ctl::RecycleState::new(),
            view2: view2::View2State::new(),
            motion: motion_ctl::MotionState::default(),
            uia: uia::UiaTracker::default(),
            ops_tx,
            ops_rx,
            restore: None,
            flash: None,
        };
        app.apply_theme();
        tab_drag::place_window(hwnd, at, scale);
        app.register_drop_target();
        launcher_ctl::register_hotkey(hwnd);
        app.auto_check_updates();
        app.init_search_index();
        system_ctl::ensure_resident_running();
        app.navigate(start, false);
        if let Some(name) = select {
            app.restore = Some(Restore {
                offset: 0.0,
                names: vec![name.clone()],
                focus: Some(name),
                reveal: true,
            });
        }
        app.load_recent();
        if open_launcher {
            let _ = app.open_launcher();
        } else {
            app.check_missing_helpers(false);
        }
        Ok(app)
    }

    pub(super) fn navigate(&mut self, target: String, record: bool) {
        if record && !self.model.path.is_empty() && self.model.path != target {
            self.history.visit(self.model.path.clone());
        }
        self.view2.dirsize.cancel_all();
        self.view2.groups = None;
        self.view2.tags.entry_tags.clear();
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
        self.vp.count = 0;
        self.vp.jump_to(0.0);
        self.dirty_list = true;
        self.dirty_chrome = true;
        // Errors here only affect layout; the next resize retries.
        let _ = self.apply_preview_layout();
    }
}
