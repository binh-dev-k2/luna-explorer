//! Main window state: navigation, selection, input and frame production.

use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

#[path = "actions.rs"]
mod actions;
#[path = "input.rs"]
mod input;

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
    VK_END, VK_F5, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_UP,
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
        self.flash = None;
        self.restore = None;
        self.hover = None;
        self.vp.count = 0;
        self.vp.jump_to(0.0);
        self.dirty_list = true;
        self.dirty_chrome = true;
    }

    fn open_selected(&mut self) {
        let target = self.sel.single().or(self.sel.focus);
        let Some(e) = target.and_then(|i| self.model.entries.get(i)) else {
            return;
        };
        let full = path::join(&self.model.path, &e.name);
        if e.is_dir {
            self.navigate(full, true);
        } else {
            let wide = path::to_wide_z(&full);
            // SAFETY: `wide` is NUL-terminated; ShellExecute launches the default handler.
            unsafe {
                ShellExecuteW(
                    Some(self.hwnd),
                    w!("open"),
                    PCWSTR(wide.as_ptr()),
                    None,
                    None,
                    SW_SHOWNORMAL,
                )
            };
        }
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

    fn status(&self) -> String {
        let n = self.model.entries.len();
        if self.is_home() {
            return format!("{} drives", self.drives.len());
        }
        match &self.model.state {
            LoadState::Loading => format!("Loading\u{2026} {n}"),
            LoadState::Ready if self.flash.is_some() => self.flash.clone().unwrap_or_default(),
            LoadState::Ready if self.sel.count() > 0 => {
                format!("{} of {n} selected", self.sel.count())
            }
            LoadState::Ready if n == 1 => "1 item".to_owned(),
            LoadState::Ready => format!("{n} items"),
            LoadState::Failed(_) => String::new(),
        }
    }

    fn notice(&self) -> Option<String> {
        if self.is_home() {
            return None;
        }
        match &self.model.state {
            LoadState::Failed(msg) => Some(msg.clone()),
            LoadState::Loading if self.model.entries.is_empty() => {
                Some("Loading\u{2026}".to_owned())
            }
            LoadState::Ready if self.model.entries.is_empty() => {
                Some("This folder is empty".to_owned())
            }
            _ => None,
        }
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
        }
        self.dirty_chrome = false;
        self.dirty_toolbar = false;
        self.dirty_header = false;
        self.dirty_status = false;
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

    fn paint_toolbar(&mut self) -> Result<()> {
        let enabled = [
            self.history.can_back(),
            self.history.can_forward(),
            up_target(&self.model.path).is_some(),
            true,
        ];
        let cur = self.model.path.clone();
        self.scene
            .paint_toolbar(&self.gpu, &self.fonts, &cur, enabled, "", self.hot)
    }

    /// Home page, or the folder summary + column header.
    fn paint_content_header(&mut self) -> Result<()> {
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
        self.scene.paint_header(
            &self.gpu,
            &self.fonts,
            self.model.sort,
            self.model.descending,
            &summary,
            self.header_hot,
        )
    }
}

impl HostApp for App {
    fn wants_frames(&self) -> bool {
        self.vp.is_animating()
    }

    fn tick(&mut self) -> Result<()> {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map_or(1.0 / 120.0, |t| (now - t).as_secs_f32());
        self.last_tick = Some(now);
        self.vp.step(dt);
        self.render()
    }

    fn resize(&mut self, width: u32, height: u32, scale: f32) -> Result<()> {
        if (scale - self.scene.scale).abs() > f32::EPSILON {
            let first = self.vp.offset / self.vp.row_h.max(1.0);
            self.fonts = Fonts::new(&self.gpu.dwrite, scale)?;
            self.vp.row_h = (ROW_DIP * scale).round();
            self.vp.jump_to(first * self.vp.row_h);
        }
        self.scene.layout(width, height, scale)?;
        self.rebuild_sidebar();
        self.vp.height = self.scene.list_height();
        self.dirty_list = true;
        self.dirty_chrome = true;
        self.render()
    }

    fn message(&mut self, _hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Result<bool> {
        let (x, y) = mouse_point(lparam);
        match msg {
            WM_SETTINGCHANGE => {
                // Light/dark app mode or accent colour changed in Windows Settings.
                palette::refresh();
                self.apply_theme();
                self.render()?;
                return Ok(false);
            }
            WM_DEVICECHANGE => {
                // Drive plugged/unplugged or media changed: refresh This PC.
                self.drives = places::drives();
                self.rebuild_sidebar();
                self.paint_sidebar()?;
                self.render()?;
                return Ok(false);
            }
            WM_RBUTTONDOWN => self.on_right_down(x, y)?,
            WM_CONTEXTMENU => return self.on_context_menu(lparam),
            WM_OPDONE => {
                self.on_ops_done();
                self.render()?;
            }
            WM_LISTING => {
                let was_loading = self.model.state == LoadState::Loading;
                if self.model.drain() {
                    // Completing a listing re-sorts entries, so indices may have moved.
                    if was_loading && self.model.state != LoadState::Loading {
                        self.sel.reset(self.model.entries.len());
                        self.apply_restore();
                    }
                    self.dirty_list = true;
                    self.dirty_chrome = true;
                    self.render()?;
                }
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                self.start_animation();
                self.vp
                    .scroll_by(-f32::from(delta) / 120.0 * WHEEL_ROWS * self.vp.row_h);
            }
            WM_KEYDOWN => return self.on_key(VIRTUAL_KEY(wparam.0 as u16), false),
            WM_SYSKEYDOWN => return self.on_key(VIRTUAL_KEY(wparam.0 as u16), true),
            WM_CHAR => return self.on_char(char::from_u32(wparam.0 as u32).unwrap_or('\0')),
            WM_MOUSEMOVE => self.on_mouse_move(x, y)?,
            WM_MOUSELEAVE => self.on_mouse_move(-1.0, -1.0)?,
            WM_LBUTTONDOWN => self.on_left_down(x, y, false, wparam.0)?,
            WM_LBUTTONDBLCLK => self.on_left_down(x, y, true, wparam.0)?,
            WM_RECENT => {
                if let Some(items) = self.recent_rx.try_iter().last() {
                    self.recent = items;
                    self.rebuild_sidebar();
                    self.dirty_chrome = true;
                    self.render()?;
                }
            }
            WM_LBUTTONUP => {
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

impl App {
    /// Title and "size, files, folders" line for the current folder.
    fn summary(&self) -> paint::Summary {
        let title = path::segments(&self.model.path)
            .last()
            .map(|(l, _)| l.clone())
            .unwrap_or_default();
        let (mut files, mut folders, mut bytes) = (0usize, 0usize, 0u64);
        for e in &self.model.entries {
            if e.is_dir {
                folders += 1;
            } else {
                files += 1;
                bytes += e.size;
            }
        }
        let plural = |n: usize, one: &str| {
            if n == 1 {
                format!("1 {one}")
            } else {
                format!("{n} {one}s")
            }
        };
        let dot = " \u{2022} ";
        let stats = format!(
            "{}{dot}{}{dot}{}",
            luna_core::format::bytes(bytes),
            plural(files, "file"),
            plural(folders, "folder")
        );
        paint::Summary { title, stats }
    }
}

impl App {
    /// Re-applies colours after a theme change: title bar, every surface and all rows.
    fn apply_theme(&mut self) {
        luna_ui::host::set_dark_titlebar(self.hwnd, palette::is_dark());
        self.scene.force_thumb_repaint();
        self.dirty_list = true;
        self.dirty_chrome = true;
    }
}

/// Local hour 0..=23 for the Home greeting.
fn local_hour() -> u16 {
    // SAFETY: Returns the current local time by value.
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }.wHour
}

impl App {
    /// Loads recent files on a COM worker thread; the result arrives as `WM_RECENT`.
    fn load_recent(&self) {
        let tx = self.recent_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: This worker owns its COM apartment for the shell-link reads.
            let _ = unsafe {
                windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                )
            };
            // A closed receiver only means the window is gone.
            let _ = tx.send(luna_core::recent::recent_items(24));
            // SAFETY: Posting to our window from a worker thread.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_RECENT,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }

    /// Opens a Home card: folders navigate, files launch with their default app.
    fn open_card(&mut self, i: usize) {
        let Some(card) = self.home_cards.get(i).cloned() else {
            return;
        };
        if let home::CardKind::Recent { is_dir: false } = card.kind {
            let wide = path::to_wide_z(&card.path);
            // SAFETY: `wide` is NUL-terminated; ShellExecute launches the default handler.
            unsafe {
                ShellExecuteW(
                    Some(self.hwnd),
                    w!("open"),
                    PCWSTR(wide.as_ptr()),
                    None,
                    None,
                    SW_SHOWNORMAL,
                )
            };
            return;
        }
        self.navigate(card.path, true);
    }
}

impl App {
    fn grid(&self) -> GridGeom {
        GridGeom::new(self.scene.list_w() as f32, self.scene.scale)
    }

    fn row_height(&self) -> f32 {
        match self.view {
            crate::layout::View::Details => (ROW_DIP * self.scene.scale).round(),
            crate::layout::View::Grid => self.grid().tile_h,
        }
    }

    /// Number of virtual rows: one per entry, or one per line of tiles.
    fn virtual_rows(&self) -> usize {
        let n = self.model.entries.len();
        match self.view {
            crate::layout::View::Details => n,
            crate::layout::View::Grid => self.grid().rows(n),
        }
    }

    /// Virtual row containing entry `i`.
    fn row_of(&self, i: usize) -> usize {
        match self.view {
            crate::layout::View::Details => i,
            crate::layout::View::Grid => i / self.grid().cols.max(1),
        }
    }

    /// Entry under window x and list-relative y.
    fn item_at(&self, x: f32, list_y: f32) -> Option<usize> {
        let row = self.vp.row_at(list_y)?;
        match self.view {
            crate::layout::View::Details => Some(row),
            crate::layout::View::Grid => {
                let lx = x - self.scene.sidebar_w as f32;
                self.grid().item_at(row, lx, self.model.entries.len())
            }
        }
    }

    /// Switches Details/Grid keeping the focused (or first visible) entry in view.
    fn set_view(&mut self, view: crate::layout::View) {
        if view == self.view {
            return;
        }
        let anchor = self.sel.focus.unwrap_or_else(|| match self.view {
            crate::layout::View::Details => (self.vp.offset / self.vp.row_h.max(1.0)) as usize,
            crate::layout::View::Grid => {
                (self.vp.offset / self.vp.row_h.max(1.0)) as usize * self.grid().cols
            }
        });
        self.view = view;
        self.vp.row_h = self.row_height();
        self.vp.count = self.virtual_rows();
        self.vp.jump_to(self.row_of(anchor) as f32 * self.vp.row_h);
        self.dirty_list = true;
        self.dirty_status = true;
    }

    fn paint_status(&mut self) -> Result<()> {
        let text = self.status();
        self.scene
            .paint_status(&self.gpu, &self.fonts, &text, self.view, self.status_hot)
    }
}
