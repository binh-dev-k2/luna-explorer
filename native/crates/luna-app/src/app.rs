//! Main window state: navigation, selection, input and frame production.

use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

#[path = "actions.rs"]
mod actions;
#[path = "chrome.rs"]
mod chrome;
#[path = "host_impl.rs"]
mod host_impl;
#[path = "input.rs"]
mod input;
#[path = "menu_input.rs"]
mod menu_input;
#[path = "preview_ctl.rs"]
mod preview_ctl;
#[path = "search.rs"]
mod search;
#[path = "tabs.rs"]
mod tabs;
#[path = "view.rs"]
mod view;

use crate::grid::GridGeom;
use crate::home::{self, HOME};
use crate::icons::IconCache;
use crate::layout::{hit_test, Button, Hit, ROW_DIP};
use crate::model::{DirModel, LoadState};
use crate::nav::History;
use crate::paint::{self, RowStyle};
use crate::scene::Scene;
use crate::selection::Selection;
use crate::sidebar;
use actions::{OpResult, Restore};
use luna_core::path;
use luna_core::places::{self, Drive, Place};
use luna_core::recent::RecentItem;
use luna_render::GpuDevice;
use luna_ui::host::{mouse_point, HostApp, WM_MOUSELEAVE};
use luna_ui::palette;
use luna_ui::theme::Fonts;
use luna_ui::viewport::{thumb_geometry, Viewport};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN,
    VK_END, VK_ESCAPE, VK_F5, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT,
    VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SW_SHOWNORMAL, WM_APP, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SYSKEYDOWN, WM_XBUTTONUP,
};

/// Posted by listing workers when new results are queued.
const WM_LISTING: u32 = WM_APP + 1;
/// Posted by file-operation workers when an operation finished.
const WM_OPDONE: u32 = WM_APP + 2;
/// Posted when the recent-items worker finished.
const WM_RECENT: u32 = WM_APP + 3;
const WM_MBUTTONUP: u32 = 0x0208;
/// Posted when a preview load finished.
const WM_PREVIEW: u32 = WM_APP + 4;
const WHEEL_ROWS: f32 = 3.0;
const TYPE_RESET: Duration = Duration::from_millis(900);
const XBUTTON1: u16 = 1;
/// Mouse-message key-state flags (winuser.h).
const MK_SHIFT: usize = 0x0004;
const MK_CONTROL: usize = 0x0008;
/// `WM_DEVICECHANGE` (dbt.h): sent when drives are added or removed.
const WM_DEVICECHANGE: u32 = 0x0219;
const WM_SETTINGCHANGE: u32 = 0x001A;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_CONTEXTMENU: u32 = 0x007B;

pub struct App {
    hwnd: HWND,
    gpu: GpuDevice,
    scene: Scene,
    fonts: Fonts,
    icons: IconCache,
    vp: Viewport,
    model: DirModel,
    history: History,
    sel: Selection,
    hover: Option<usize>,
    drag_grab: Option<f32>,
    last_tick: Option<Instant>,
    typed: String,
    typed_at: Instant,
    dirty_list: bool,
    dirty_chrome: bool,
    dirty_toolbar: bool,
    dirty_header: bool,
    dirty_status: bool,
    dirty_preview: bool,
    dirty_tabs: bool,
    /// Parked tab states; the active slot is `None` (its state lives in the fields above).
    tabs: Vec<Option<tabs::TabState>>,
    active_tab: usize,
    closed: Vec<String>,
    tab_hot: Option<crate::tabstrip::TabHit>,
    preview_open: bool,
    preview_hot: bool,
    preview: luna_core::preview::Preview,
    /// Path the pane currently describes.
    preview_for: Option<String>,
    preview_gen: u64,
    preview_tx: Sender<(u64, luna_core::preview::Preview)>,
    preview_rx: Receiver<(u64, luna_core::preview::Preview)>,
    /// Search box has keyboard focus.
    search_active: bool,
    view: crate::layout::View,
    status_hot: Option<crate::layout::View>,
    /// Hovered/pressed toolbar control.
    hot: paint::Hot,
    header_hot: Option<luna_core::sort::SortKey>,
    recent: Vec<RecentItem>,
    recent_tx: Sender<Vec<RecentItem>>,
    recent_rx: Receiver<Vec<RecentItem>>,
    places: Vec<Place>,
    drives: Vec<Drive>,
    side_items: Vec<sidebar::Item>,
    side_hover: Option<usize>,
    home_cards: Vec<home::Card>,
    home_sections: Vec<home::Section>,
    home_hover: Option<usize>,
    ops_tx: Sender<OpResult>,
    ops_rx: Receiver<OpResult>,
    restore: Option<Restore>,
    /// One-shot status message (operation result), cleared on navigation.
    flash: Option<String>,
}

impl App {
    pub fn new(hwnd: HWND, dpi: u32, start: String) -> Result<Self> {
        let gpu = GpuDevice::new()?;
        let scene = Scene::new(&gpu, hwnd)?;
        let scale = dpi as f32 / 96.0;
        let fonts = Fonts::new(&gpu.dwrite, scale)?;
        let (ops_tx, ops_rx) = channel();
        let (recent_tx, recent_rx) = channel();
        let (preview_tx, preview_rx) = channel();
        let mut app = Self {
            hwnd,
            gpu,
            scene,
            fonts,
            icons: IconCache::new()?,
            vp: Viewport::new((ROW_DIP * scale).round(), 0, 1.0),
            model: DirModel::new(),
            history: History::default(),
            sel: Selection::default(),
            hover: None,
            drag_grab: None,
            last_tick: None,
            typed: String::new(),
            typed_at: Instant::now(),
            dirty_list: true,
            dirty_chrome: true,
            dirty_toolbar: false,
            dirty_header: false,
            dirty_status: false,
            dirty_preview: false,
            dirty_tabs: false,
            tabs: vec![None],
            active_tab: 0,
            closed: Vec::new(),
            tab_hot: None,
            preview_open: false,
            preview_hot: false,
            preview: luna_core::preview::Preview::None,
            preview_for: None,
            preview_gen: 0,
            preview_tx,
            preview_rx,
            search_active: false,
            view: crate::layout::View::Details,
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
            home_cards: Vec::new(),
            home_sections: Vec::new(),
            home_hover: None,
            ops_tx,
            ops_rx,
            restore: None,
            flash: None,
        };
        app.navigate(start, false);
        app.load_recent();
        Ok(app)
    }

    fn navigate(&mut self, target: String, record: bool) {
        if record && !self.model.path.is_empty() && self.model.path != target {
            self.history.visit(self.model.path.clone());
        }
        let hwnd = self.hwnd.0 as usize;
        if target == HOME {
            self.model.show_home(HOME);
            self.rebuild_sidebar();
            self.load_recent();
        } else {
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
        }
        self.sel.reset(0);
        self.preview_for = None;
        self.preview = luna_core::preview::Preview::None;
        self.dirty_preview = true;
        self.search_active = false;
        self.flash = None;
        self.restore = None;
        self.hover = None;
        self.vp.count = 0;
        self.vp.jump_to(0.0);
        self.dirty_list = true;
        self.dirty_chrome = true;
        // Errors here only affect layout; the next resize retries.
        let _ = self.apply_preview_layout();
    }

    fn press(&mut self, button: Button) {
        let cur = self.model.path.clone();
        match button {
            Button::Back => {
                if let Some(p) = self.history.go_back(cur) {
                    self.navigate(p, false);
                }
            }
            Button::Forward => {
                if let Some(p) = self.history.go_forward(cur) {
                    self.navigate(p, false);
                }
            }
            Button::Up => {
                if let Some(p) = up_target(&cur) {
                    self.navigate(p, true);
                }
            }
            Button::Refresh => self.navigate(cur, false),
            Button::Theme => {
                palette::set_mode(palette::mode().next());
                self.apply_theme();
                self.flash = Some(palette::mode().label().to_owned());
            }
        }
    }

    /// Applies a selection change, repaints visible rows and optionally scrolls `reveal` into view.
    fn change_selection(
        &mut self,
        f: impl FnOnce(&mut Selection),
        reveal: Option<usize>,
    ) -> Result<()> {
        self.sel.grow(self.model.entries.len());
        f(&mut self.sel);
        let style = row_style(
            &self.sel,
            self.view,
            self.grid(),
            self.vp.row_h,
            self.scene.list_w(),
            self.hover,
        );
        self.scene
            .repaint_visible(&self.fonts, &self.icons, &self.model.entries, &style)?;
        self.update_preview();
        if let Some(r) = reveal {
            self.start_animation();
            self.vp.ensure_visible(self.row_of(r));
        }
        self.dirty_chrome = true;
        self.render()
    }

    fn start_animation(&mut self) {
        if !self.vp.is_animating() {
            self.last_tick = None;
        }
    }

    fn is_home(&self) -> bool {
        self.model.path == HOME
    }

    fn render(&mut self) -> Result<()> {
        if self.dirty_list {
            self.vp.row_h = self.row_height();
            self.vp.count = self.virtual_rows();
            self.vp.reclamp();
            self.scene.invalidate_list(self.vp.content_height())?;
            self.dirty_list = false;
        }
        if self.dirty_chrome {
            self.paint_toolbar()?;
            self.paint_content_header()?;
            self.scene.set_home_mode(self.is_home())?;
            self.scene
                .set_notice(&self.gpu, &self.fonts, self.notice().as_deref())?;
            self.paint_sidebar()?;
            self.paint_status()?;
            self.paint_preview()?;
            self.paint_tabs()?;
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
        let style = row_style(
            &self.sel,
            self.view,
            self.grid(),
            self.vp.row_h,
            self.scene.list_w(),
            self.hover,
        );
        self.scene.sync_list(
            &self.fonts,
            &self.icons,
            &self.model.entries,
            &self.vp,
            &style,
        )?;
        self.scene.sync_thumb(&self.gpu, &self.fonts, &self.vp)?;
        // SAFETY: Commits this thread's pending composition changes.
        unsafe { self.gpu.dcomp.Commit() }
    }
}

/// Row painting style borrowing only the selection (keeps other `App` fields free to mutate).
fn row_style(
    sel: &Selection,
    view: crate::layout::View,
    grid: GridGeom,
    row_h: f32,
    list_w: u32,
    hover: Option<usize>,
) -> RowStyle<'_> {
    RowStyle {
        view,
        grid,
        row_h,
        width: list_w as f32,
        selection: sel,
        hover,
    }
}

/// Number of rows a selection is sized for (used to clear while keeping capacity).
fn sel_len(sel: &Selection) -> usize {
    sel.capacity()
}

/// Up from a folder goes to its parent; up from a drive or share root goes to Home.
fn up_target(cur: &str) -> Option<String> {
    if cur == HOME {
        return None;
    }
    path::parent(cur).or_else(|| Some(HOME.to_owned()))
}
