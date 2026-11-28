//! Application state: input handling and frame production.

use std::time::{Duration, Instant};

use crate::bench::Bench;
use crate::data::ROW_COUNT;
use crate::scene::{thumb_geometry, Scene};
use luna_render::GpuDevice;
use luna_ui::metrics::{self, FrameStats};
use luna_ui::theme::{Fonts, ROW_DIP};
use luna_ui::viewport::Viewport;
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, VIRTUAL_KEY, VK_DOWN, VK_END, VK_F12, VK_HOME, VK_NEXT, VK_PRIOR,
    VK_UP,
};

/// Rows pre-rendered above and below the viewport.
const MARGIN_ROWS: usize = 8;
const WHEEL_ROWS: f32 = 3.0;
const SCROLLBAR_HIT_DIP: f32 = 16.0;
const LIVE_WINDOW_FRAMES: usize = 240;

pub struct App {
    hwnd: HWND,
    gpu: GpuDevice,
    scene: Scene,
    fonts: Fonts,
    vp: Viewport,
    selected: Option<usize>,
    hover: Option<usize>,
    drag_grab: Option<f32>,
    overlay_on: bool,
    live: FrameStats,
    last_tick: Option<Instant>,
    last_cpu: Duration,
    last_rows: usize,
    started: Instant,
    pub first_frame_ms: Option<f32>,
    pub bench: Option<Bench>,
    refresh: u32,
}

impl App {
    pub fn new(hwnd: HWND, started: Instant, dpi: u32, bench: Option<Bench>) -> Result<Self> {
        let gpu = GpuDevice::new()?;
        let scene = Scene::new(&gpu, hwnd)?;
        let scale = dpi as f32 / 96.0;
        let fonts = Fonts::new(&gpu.dwrite, scale)?;
        let vp = Viewport::new((ROW_DIP * scale).round(), ROW_COUNT, 1.0);
        Ok(Self {
            hwnd,
            gpu,
            scene,
            fonts,
            vp,
            selected: None,
            hover: None,
            drag_grab: None,
            overlay_on: bench.is_some(),
            live: FrameStats::default(),
            last_tick: None,
            last_cpu: Duration::ZERO,
            last_rows: 0,
            started,
            first_frame_ms: None,
            bench,
            refresh: metrics::refresh_hz(),
        })
    }

    pub fn scale(&self) -> f32 {
        self.scene.scale
    }

    /// `true` while the message loop must keep producing frames at vsync.
    pub fn wants_frames(&self) -> bool {
        self.vp.is_animating() || self.bench.as_ref().is_some_and(Bench::is_scrolling)
    }

    pub fn on_resize(&mut self, width: u32, height: u32, scale: f32) -> Result<()> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        if (scale - self.scene.scale).abs() > f32::EPSILON || self.first_frame_ms.is_none() {
            let first_row = self.vp.offset / self.vp.row_h.max(1.0);
            self.fonts = Fonts::new(&self.gpu.dwrite, scale)?;
            self.vp.row_h = (ROW_DIP * scale).round();
            self.vp.jump_to(first_row * self.vp.row_h);
        }
        let header_h = (luna_ui::theme::HEADER_DIP * scale).round() as u32;
        self.vp.height = height.saturating_sub(header_h) as f32;
        self.vp.reclamp();
        self.scene
            .layout(&self.gpu, &self.fonts, width, height, scale, &self.vp)?;
        self.render(0)
    }

    /// Advances animations by one vsync and renders.
    pub fn tick(&mut self) -> Result<()> {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map_or(1.0 / self.refresh as f32, |t| (now - t).as_secs_f32());
        self.last_tick = Some(now);
        if let Some(bench) = self.bench.as_mut() {
            if bench.is_scrolling() {
                let next = bench.next_offset(self.vp.offset, self.vp.max_offset(), dt);
                self.vp.jump_to(next);
            }
        }
        if !self.bench.as_ref().is_some_and(Bench::is_scrolling) {
            self.vp.step(dt);
        }
        self.render(0)?;
        if !self.wants_frames() {
            self.last_tick = None;
        }
        Ok(())
    }

    /// Called by the message loop when idle; drives bench phases that need no frames.
    pub fn poll_bench(&mut self) -> bool {
        let Some(bench) = self.bench.as_mut() else {
            return false;
        };
        bench.poll(self.refresh, self.first_frame_ms, self.gpu.is_software)
    }

    pub fn on_wheel(&mut self, delta: i16) {
        self.begin_animation();
        self.vp
            .scroll_by(-f32::from(delta) / 120.0 * WHEEL_ROWS * self.vp.row_h);
    }

    pub fn on_key(&mut self, vk: VIRTUAL_KEY) -> Result<()> {
        if vk == VK_F12 {
            self.overlay_on = !self.overlay_on;
            return self.render(0);
        }
        let last = self.vp.count.saturating_sub(1);
        let page = self.vp.page_rows();
        let cur = self.selected.unwrap_or(0);
        let next = match vk {
            VK_DOWN => (cur + 1).min(last),
            VK_UP => cur.saturating_sub(1),
            VK_NEXT => (cur + page).min(last),
            VK_PRIOR => cur.saturating_sub(page),
            VK_HOME => 0,
            VK_END => last,
            _ => return Ok(()),
        };
        self.select(Some(next))?;
        self.begin_animation();
        self.vp.ensure_visible(next);
        Ok(())
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) -> Result<()> {
        if let Some(grab) = self.drag_grab {
            self.drag_thumb_to(y - grab);
            return self.render(0);
        }
        let row = self.row_at(x, y);
        if row != self.hover {
            let old = std::mem::replace(&mut self.hover, row);
            let rows: Vec<usize> = [old, row].into_iter().flatten().collect();
            let painted =
                self.scene
                    .repaint_rows(&self.fonts, &self.vp, &rows, self.selected, self.hover)?;
            return self.render(painted);
        }
        Ok(())
    }

    pub fn on_mouse_leave(&mut self) -> Result<()> {
        self.on_mouse_move(-1.0, -1.0)
    }

    pub fn on_left_down(&mut self, x: f32, y: f32) -> Result<()> {
        let header = self.scene.header_h as f32;
        if x >= self.scene.width as f32 - SCROLLBAR_HIT_DIP * self.scale() && y >= header {
            let (h, ty) = thumb_geometry(&self.vp, 32.0 * self.scale());
            let local = y - header;
            let grab = if (ty..ty + h).contains(&local) {
                local - ty
            } else {
                h / 2.0
            };
            self.drag_grab = Some(grab + header);
            // SAFETY: Capturing the mouse for our own window during a drag.
            unsafe { SetCapture(self.hwnd) };
            self.drag_thumb_to(y - grab - header);
            return self.render(0);
        }
        let row = self.row_at(x, y);
        if row.is_some() {
            self.select(row)?;
        }
        Ok(())
    }

    pub fn on_left_up(&mut self) {
        if self.drag_grab.take().is_some() {
            // SAFETY: Releasing a capture we set.
            let _ = unsafe { ReleaseCapture() };
        }
    }

    fn drag_thumb_to(&mut self, thumb_top: f32) {
        let (h, _) = thumb_geometry(&self.vp, 32.0 * self.scale());
        let track = (self.vp.height - h).max(1.0);
        self.vp
            .jump_to((thumb_top / track).clamp(0.0, 1.0) * self.vp.max_offset());
    }

    fn row_at(&self, _x: f32, y: f32) -> Option<usize> {
        self.vp.row_at(y - self.scene.header_h as f32)
    }

    fn select(&mut self, row: Option<usize>) -> Result<()> {
        let old = std::mem::replace(&mut self.selected, row);
        let rows: Vec<usize> = [old, row].into_iter().flatten().collect();
        let painted =
            self.scene
                .repaint_rows(&self.fonts, &self.vp, &rows, self.selected, self.hover)?;
        self.render(painted)
    }

    fn begin_animation(&mut self) {
        if !self.wants_frames() {
            self.live.break_sequence();
            self.last_tick = None;
        }
    }

    /// Syncs visuals with state and commits one frame. `extra_rows` were already painted.
    pub fn render(&mut self, extra_rows: usize) -> Result<()> {
        let t0 = Instant::now();
        match self.render_inner() {
            Ok(rows) => {
                self.last_rows = rows + extra_rows;
                self.last_cpu = t0.elapsed();
                self.record_frame();
                Ok(())
            }
            Err(e) if self.gpu.is_lost() => self.recover().map_err(|_| e),
            Err(e) => Err(e),
        }
    }

    fn render_inner(&mut self) -> Result<usize> {
        let rows = self.scene.sync_list(
            &self.fonts,
            &self.vp,
            MARGIN_ROWS,
            self.selected,
            self.hover,
        )?;
        self.scene.sync_thumb(&self.gpu, &self.fonts, &self.vp)?;
        let lines = self.overlay_on.then(|| self.overlay_lines());
        self.scene
            .set_overlay(&self.gpu, &self.fonts, lines.as_deref())?;
        // SAFETY: Commits all pending changes made on this thread's device.
        unsafe { self.gpu.dcomp.Commit()? };
        Ok(rows)
    }

    fn record_frame(&mut self) {
        let now = Instant::now();
        if self.first_frame_ms.is_none() {
            self.first_frame_ms = Some((now - self.started).as_secs_f32() * 1000.0);
        }
        // Only frames produced by the vsync-paced animation loop count toward FPS statistics.
        if self.last_tick.is_some() {
            if self.live.frames() > LIVE_WINDOW_FRAMES {
                self.live.clear();
            }
            self.live.record(now, self.last_cpu, self.last_rows);
            if let Some(bench) = self.bench.as_mut() {
                bench.record(now, self.last_cpu, self.last_rows);
            }
        }
    }

    fn overlay_lines(&self) -> Vec<String> {
        vec![
            format!(
                "FPS {:6.1}   display {} Hz",
                self.live.avg_fps(),
                self.refresh
            ),
            format!(
                "frame cpu {:5.2} ms (avg {:4.2})",
                self.last_cpu.as_secs_f32() * 1000.0,
                self.live.cpu_avg_ms()
            ),
            format!(
                "rows painted {:3}   offset {:>9.0}",
                self.last_rows, self.vp.offset
            ),
            format!("private RAM {:6.1} MiB", metrics::private_mib()),
            format!(
                "startup {:5.0} ms   {}",
                self.first_frame_ms.unwrap_or(0.0),
                if self.gpu.is_software { "WARP" } else { "GPU" }
            ),
            "F12 toggles this overlay".to_owned(),
        ]
    }

    /// Recreates every GPU object after a device loss.
    fn recover(&mut self) -> Result<()> {
        let (w, h, s) = (self.scene.width, self.scene.height, self.scale());
        self.gpu = GpuDevice::new()?;
        self.scene = Scene::new(&self.gpu, self.hwnd)?;
        self.fonts = Fonts::new(&self.gpu.dwrite, s)?;
        self.scene
            .layout(&self.gpu, &self.fonts, w, h, s, &self.vp)?;
        self.render_inner().map(|_| ())
    }
}
