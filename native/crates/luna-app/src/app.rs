//! Main window state: navigation, selection, input and frame production.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use crate::icons::IconCache;
use crate::layout::{hit_test, Button, Hit, ROW_DIP};
use crate::model::{DirModel, LoadState};
use crate::nav::History;
use crate::paint::RowStyle;
use crate::scene::Scene;
use crate::selection::Selection;
use crate::sidebar;
use luna_core::path;
use luna_core::places::{self, Drive, Place};
use luna_render::GpuDevice;
use luna_ui::host::{mouse_point, HostApp, WM_MOUSELEAVE};
use luna_ui::theme::Fonts;
use luna_ui::viewport::{thumb_geometry, Viewport};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DOWN, VK_END,
    VK_F5, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SW_SHOWNORMAL, WM_APP, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SYSKEYDOWN, WM_XBUTTONUP,
};

/// Posted by listing workers when new results are queued.
const WM_LISTING: u32 = WM_APP + 1;
const WHEEL_ROWS: f32 = 3.0;
const TYPE_RESET: Duration = Duration::from_millis(900);
const XBUTTON1: u16 = 1;
/// Mouse-message key-state flags (winuser.h).
const MK_SHIFT: usize = 0x0004;
const MK_CONTROL: usize = 0x0008;
/// `WM_DEVICECHANGE` (dbt.h): sent when drives are added or removed.
const WM_DEVICECHANGE: u32 = 0x0219;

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
    places: Vec<Place>,
    drives: Vec<Drive>,
    side_items: Vec<sidebar::Item>,
    side_hover: Option<usize>,
}

impl App {
    pub fn new(hwnd: HWND, dpi: u32, start: String) -> Result<Self> {
        let gpu = GpuDevice::new()?;
        let scene = Scene::new(&gpu, hwnd)?;
        let scale = dpi as f32 / 96.0;
        let fonts = Fonts::new(&gpu.dwrite, scale)?;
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
            places: places::known_folders(),
            drives: places::drives(),
            side_items: Vec::new(),
            side_hover: None,
        };
        app.navigate(start, false);
        Ok(app)
    }

    fn navigate(&mut self, target: String, record: bool) {
        if record && !self.model.path.is_empty() && self.model.path != target {
            self.history.visit(self.model.path.clone());
        }
        let hwnd = self.hwnd.0 as usize;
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
        self.sel.reset(0);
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
                if let Some(p) = path::parent(&cur) {
                    self.navigate(p, true);
                }
            }
            Button::Refresh => self.navigate(cur, false),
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
        let style = row_style(&self.sel, self.vp.row_h, self.scene.list_w(), self.hover);
        self.scene
            .repaint_visible(&self.fonts, &self.icons, &self.model.entries, &style)?;
        if let Some(r) = reveal {
            self.start_animation();
            self.vp.ensure_visible(r);
        }
        self.dirty_chrome = true;
        self.render()
    }

    fn start_animation(&mut self) {
        if !self.vp.is_animating() {
            self.last_tick = None;
        }
    }

    fn status(&self) -> String {
        let n = self.model.entries.len();
        match &self.model.state {
            LoadState::Loading => format!("Loading\u{2026} {n}"),
            LoadState::Ready if self.sel.count() > 0 => {
                format!("{} of {n} selected", self.sel.count())
            }
            LoadState::Ready if n == 1 => "1 item".to_owned(),
            LoadState::Ready => format!("{n} items"),
            LoadState::Failed(_) => String::new(),
        }
    }

    fn notice(&self) -> Option<String> {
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
            self.vp.count = self.model.entries.len();
            self.vp.reclamp();
            self.scene.invalidate_list(self.vp.content_height())?;
            self.dirty_list = false;
        }
        if self.dirty_chrome {
            let enabled = [
                self.history.can_back(),
                self.history.can_forward(),
                path::parent(&self.model.path).is_some(),
                true,
            ];
            let (cur, status) = (self.model.path.clone(), self.status());
            self.scene
                .paint_toolbar(&self.gpu, &self.fonts, &cur, enabled, &status)?;
            self.scene.paint_header(
                &self.gpu,
                &self.fonts,
                self.model.sort,
                self.model.descending,
            )?;
            self.scene
                .set_notice(&self.gpu, &self.fonts, self.notice().as_deref())?;
            self.paint_sidebar()?;
            self.dirty_chrome = false;
        }
        let style = row_style(&self.sel, self.vp.row_h, self.scene.list_w(), self.hover);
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

    fn on_key(&mut self, vk: VIRTUAL_KEY, alt: bool) -> Result<bool> {
        if alt {
            let button = match vk {
                VK_LEFT => Button::Back,
                VK_RIGHT => Button::Forward,
                VK_UP => Button::Up,
                _ => return Ok(false),
            };
            self.press(button);
            return self.render().map(|()| true);
        }
        // SAFETY: Reads the current keyboard state of this thread.
        let ctrl = unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } < 0;
        // SAFETY: As above.
        let shift = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
        let last = self.vp.count.saturating_sub(1);
        let cur = self.sel.focus;
        let page = self.vp.page_rows();
        let next = match vk {
            VK_RETURN => return self.act(|a| a.open_selected()),
            VK_BACK => return self.act(|a| a.press(Button::Up)),
            VK_F5 => return self.act(|a| a.press(Button::Refresh)),
            _ if ctrl && vk.0 == u16::from(b'H') => {
                return self.act(|a| {
                    a.model.show_hidden = !a.model.show_hidden;
                    a.press(Button::Refresh);
                })
            }
            _ if self.vp.count == 0 => return Ok(false),
            _ if ctrl && vk.0 == u16::from(b'A') => {
                return self
                    .change_selection(Selection::select_all, None)
                    .map(|()| true)
            }
            VK_DOWN => cur.map_or(0, |c| (c + 1).min(last)),
            VK_UP => cur.map_or(0, |c| c.saturating_sub(1)),
            VK_NEXT => cur.map_or(0, |c| (c + page).min(last)),
            VK_PRIOR => cur.map_or(0, |c| c.saturating_sub(page)),
            VK_HOME => 0,
            VK_END => last,
            _ => return Ok(false),
        };
        let apply = move |s: &mut Selection| {
            if shift {
                s.extend_to(next, ctrl)
            } else {
                s.click(next)
            }
        };
        self.change_selection(apply, Some(next)).map(|()| true)
    }

    fn act(&mut self, f: impl FnOnce(&mut Self)) -> Result<bool> {
        f(self);
        self.render().map(|()| true)
    }

    fn on_char(&mut self, ch: char) -> Result<bool> {
        if ch.is_control() || self.model.entries.is_empty() {
            return Ok(false);
        }
        if self.typed_at.elapsed() > TYPE_RESET {
            self.typed.clear();
        }
        self.typed_at = Instant::now();
        self.typed.push(ch);
        let from = if self.typed.chars().count() == 1 {
            self.sel.focus.unwrap_or(usize::MAX)
        } else {
            self.sel.focus.map_or(0, |s| s.wrapping_sub(1))
        };
        match self.model.find_prefix(&self.typed, from) {
            Some(i) => self
                .change_selection(|s| s.click(i), Some(i))
                .map(|()| true),
            None => Ok(true),
        }
    }

    fn paint_sidebar(&mut self) -> Result<()> {
        let cur = self.model.path.clone();
        self.scene.paint_sidebar(
            &self.gpu,
            &self.fonts,
            &self.side_items,
            &cur,
            self.side_hover,
        )
    }

    fn rebuild_sidebar(&mut self) {
        self.side_items = sidebar::build(&self.places, &self.drives, self.scene.scale);
    }

    /// Clickable sidebar item under a window point.
    fn sidebar_hit(&self, x: f32, y: f32) -> Option<usize> {
        let top = self.scene.toolbar_h() as f32;
        if y < top || x < 0.0 || x >= self.scene.sidebar_w as f32 {
            return None;
        }
        sidebar::hit(&self.side_items, y - top)
    }

    /// Toolbar uses window coordinates; header/list use coordinates right of the sidebar.
    fn hit(&self, x: f32, y: f32) -> Hit {
        let s = self.scene.scale;
        if y < self.scene.toolbar_h() as f32 {
            return hit_test(x, y, self.scene.width as f32, s, &self.scene.crumbs);
        }
        let lx = x - self.scene.sidebar_w as f32;
        if lx < 0.0 {
            return Hit::Nothing;
        }
        hit_test(lx, y, self.scene.list_w() as f32, s, &[])
    }

    fn on_left_down(&mut self, x: f32, y: f32, double: bool, keys: usize) -> Result<()> {
        let s = self.scene.scale;
        if let Some(path) = self
            .sidebar_hit(x, y)
            .and_then(|i| self.side_items[i].path.clone())
        {
            self.navigate(path, true);
            return self.render();
        }
        match self.hit(x, y) {
            Hit::Button(b) => {
                self.press(b);
                self.render()
            }
            Hit::Crumb(i) => {
                if let Some(p) = self.scene.crumb_path(i).map(str::to_owned) {
                    self.navigate(p, true);
                }
                self.render()
            }
            Hit::Header(key) => {
                self.model.set_sort(key);
                self.sel.reset(self.model.entries.len());
                self.dirty_list = true;
                self.dirty_chrome = true;
                self.render()
            }
            Hit::Scrollbar => {
                let (h, ty) = thumb_geometry(&self.vp, 32.0 * s);
                let local = y - self.scene.list_top() as f32;
                let grab = if (ty..ty + h).contains(&local) {
                    local - ty
                } else {
                    h / 2.0
                };
                self.drag_grab = Some(grab);
                // SAFETY: Capture the mouse for our window during the drag.
                unsafe { SetCapture(self.hwnd) };
                self.drag_to(local - grab);
                self.render()
            }
            Hit::List => {
                let row = self.vp.row_at(y - self.scene.list_top() as f32);
                let (ctrl, shift) = (keys & MK_CONTROL != 0, keys & MK_SHIFT != 0);
                self.change_selection(
                    |sel| match row {
                        Some(r) if shift => sel.extend_to(r, ctrl),
                        Some(r) if ctrl => sel.toggle(r),
                        Some(r) => sel.click(r),
                        None if !ctrl && !shift => sel.reset(sel_len(sel)),
                        None => {}
                    },
                    None,
                )?;
                if double && row.is_some() && !ctrl && !shift {
                    self.open_selected();
                    return self.render();
                }
                Ok(())
            }
            Hit::Nothing => Ok(()),
        }
    }

    fn drag_to(&mut self, thumb_top: f32) {
        let (h, _) = thumb_geometry(&self.vp, 32.0 * self.scene.scale);
        let track = (self.vp.height - h).max(1.0);
        self.vp
            .jump_to((thumb_top / track).clamp(0.0, 1.0) * self.vp.max_offset());
    }

    fn on_mouse_move(&mut self, x: f32, y: f32) -> Result<()> {
        let top = self.scene.list_top() as f32;
        if let Some(grab) = self.drag_grab {
            self.drag_to(y - top - grab);
            return self.render();
        }
        let side = self.sidebar_hit(x, y);
        if side != self.side_hover {
            self.side_hover = side;
            self.paint_sidebar()?;
            self.render()?;
        }
        let in_list = x >= 0.0 && matches!(self.hit(x, y), Hit::List);
        let row = if in_list {
            self.vp.row_at(y - top)
        } else {
            None
        };
        if row == self.hover {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.hover, row);
        let rows: Vec<usize> = [old, row].into_iter().flatten().collect();
        let style = row_style(&self.sel, self.vp.row_h, self.scene.list_w(), self.hover);
        self.scene
            .repaint_rows(&self.fonts, &self.icons, &self.model.entries, &rows, &style)?;
        self.render()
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
            WM_DEVICECHANGE => {
                // Drive plugged/unplugged or media changed: refresh This PC.
                self.drives = places::drives();
                self.rebuild_sidebar();
                self.paint_sidebar()?;
                self.render()?;
                return Ok(false);
            }
            WM_LISTING => {
                let was_loading = self.model.state == LoadState::Loading;
                if self.model.drain() {
                    // Completing a listing re-sorts entries, so indices may have moved.
                    if was_loading && self.model.state != LoadState::Loading {
                        self.sel.reset(self.model.entries.len());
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
            WM_LBUTTONUP => {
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
fn row_style(sel: &Selection, row_h: f32, list_w: u32, hover: Option<usize>) -> RowStyle<'_> {
    RowStyle {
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
