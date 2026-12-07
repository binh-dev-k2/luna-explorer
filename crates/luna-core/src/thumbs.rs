//! Thumbnails and per-file icons from the shell (`IShellItemImageFactory`), produced on one
//! background STA thread. The shell's thumbnail cache does the heavy lifting; the newest
//! requests (what is on screen now) are served first and the queue is bounded.

use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::path::to_wide_z;
use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_ICONONLY,
    SIIGBF_THUMBNAILONLY,
};

/// Requests beyond this many are dropped, oldest first (they scrolled away long ago).
const MAX_QUEUE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// Real content preview (photos, videos, PDFs); fails when the type has none.
    Thumb,
    /// The file's own icon (`.exe`, `.lnk`, `.ico`…).
    Icon,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// Caller's cache key, echoed back with the result.
    pub key: String,
    pub path: String,
    /// Longest side in pixels.
    pub px: u32,
    pub want: Want,
}

/// Premultiplied BGRA pixels, `width * 4` bytes per row, top-down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ready(Image),
    /// The shell has no image of that kind for this file.
    Missing,
    /// Never produced (queue cleared or overflowed); ask again if still needed.
    Dropped,
}

enum Cmd {
    Batch(Vec<Request>),
    Clear,
}

pub struct ThumbWorker {
    tx: Option<Sender<Cmd>>,
    thread: Option<JoinHandle<()>>,
    pub disk: std::sync::Arc<crate::thumb_cache::ThumbDiskConfig>,
}

impl ThumbWorker {
    /// Starts the worker; `notify` runs on it after each result is queued on the receiver.
    /// With `helper` (the path of `luna.exe`) images are made in a child process, so a
    /// crashing thumbnail handler never takes the window down; without it, in-process.
    pub fn start(
        helper: Option<std::path::PathBuf>,
        notify: impl Fn() + Send + 'static,
    ) -> (Self, Receiver<(String, Outcome)>) {
        Self::start_with_config(helper, std::sync::Arc::default(), notify)
    }

    /// Starts the worker with shared live-updatable disk-cache configuration.
    pub fn start_with_config(
        helper: Option<std::path::PathBuf>,
        disk: std::sync::Arc<crate::thumb_cache::ThumbDiskConfig>,
        notify: impl Fn() + Send + 'static,
    ) -> (Self, Receiver<(String, Outcome)>) {
        let (tx, rx) = channel();
        let (out_tx, out_rx) = channel();
        let disk_w = disk.clone();
        let thread = std::thread::spawn(move || {
            // SAFETY: This thread owns its STA for the shell's image factories.
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let mut helper = helper.map(crate::thumb_proc::Helper::new);
            let cache_dir = crate::thumb_cache::default_dir();
            let mut get = |r: &Request| {
                if r.want == Want::Thumb
                    && crate::motw::is_blocked_internet_pdf(
                        &r.path,
                        disk_w
                            .pdf_internet_thumbs
                            .load(std::sync::atomic::Ordering::Relaxed),
                    )
                {
                    return None;
                }
                let use_disk = disk_w.enabled.load(std::sync::atomic::Ordering::Relaxed);
                let stamp = if use_disk && r.want == Want::Thumb {
                    crate::thumb_cache::file_stamp(&r.path)
                } else {
                    None
                };
                if let (true, Some(ref dir), Some((modified, file_size))) =
                    (use_disk, &cache_dir, stamp)
                {
                    let key = crate::thumb_cache::ThumbKey {
                        path: &r.path,
                        modified,
                        file_size,
                        px: r.px,
                        want: r.want,
                    };
                    if let Some(hit) = crate::thumb_cache::read_cached(dir, key) {
                        return Some(hit);
                    }
                }
                let img = match helper.as_mut() {
                    Some(h) => h.fetch(&r.path, r.px, r.want),
                    None => fetch(&r.path, r.px, r.want),
                };
                if let (Some(ref im), true, Some(ref dir), Some((modified, file_size))) =
                    (&img, use_disk, &cache_dir, stamp)
                {
                    let key = crate::thumb_cache::ThumbKey {
                        path: &r.path,
                        modified,
                        file_size,
                        px: r.px,
                        want: r.want,
                    };
                    crate::thumb_cache::write_cached(dir, key, im, &disk_w);
                }
                img
            };
            run(&rx, &out_tx, &notify, &mut get);
            if init.is_ok() {
                // SAFETY: Balances the successful CoInitializeEx above.
                unsafe { CoUninitialize() };
            }
        });
        let worker = Self {
            tx: Some(tx),
            thread: Some(thread),
            disk,
        };
        (worker, out_rx)
    }

    /// Queues requests ahead of older ones.
    pub fn request(&self, batch: Vec<Request>) {
        if let Some(tx) = &self.tx {
            // A closed channel means the worker is gone; nothing to do.
            let _ = tx.send(Cmd::Batch(batch));
        }
    }

    /// Drops every queued request (folder changed).
    pub fn clear(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Cmd::Clear);
        }
    }
}

impl Drop for ThumbWorker {
    fn drop(&mut self) {
        // Closing the channel ends the loop after the image in progress.
        self.tx = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Applies a command to the queue; returns the requests it dropped.
fn apply(queue: &mut VecDeque<Request>, cmd: Cmd) -> Vec<Request> {
    match cmd {
        Cmd::Clear => queue.drain(..).collect(),
        Cmd::Batch(batch) => {
            for r in batch.into_iter().rev() {
                queue.push_front(r);
            }
            let excess = queue.len().saturating_sub(MAX_QUEUE);
            (0..excess).filter_map(|_| queue.pop_back()).collect()
        }
    }
}

fn run(
    rx: &Receiver<Cmd>,
    out: &Sender<(String, Outcome)>,
    notify: &dyn Fn(),
    get: &mut dyn FnMut(&Request) -> Option<Image>,
) {
    let mut queue = VecDeque::new();
    let mut pending_notify = 0usize;
    let mut last_notify = Instant::now();
    loop {
        // Block only while idle; otherwise just pick up whatever arrived meanwhile.
        let wait = if queue.is_empty() {
            Duration::from_secs(3600)
        } else {
            Duration::ZERO
        };
        match rx.recv_timeout(wait) {
            Ok(cmd) => {
                let mut dropped = apply(&mut queue, cmd);
                while let Ok(more) = rx.try_recv() {
                    dropped.extend(apply(&mut queue, more));
                }
                if !dropped.is_empty() {
                    for r in dropped {
                        let _ = out.send((r.key, Outcome::Dropped));
                    }
                    notify();
                    pending_notify = 0;
                    last_notify = Instant::now();
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let Some(r) = queue.pop_front() else { continue };
        let outcome = get(&r).map_or(Outcome::Missing, Outcome::Ready);
        if out.send((r.key, outcome)).is_err() {
            return;
        }
        pending_notify += 1;
        if queue.is_empty()
            || pending_notify >= 6
            || last_notify.elapsed() >= Duration::from_millis(25)
        {
            notify();
            pending_notify = 0;
            last_notify = Instant::now();
        }
    }
}

/// Asks the shell (or in-proc WIC for raster images under Low IL) for the image; `None` when missing.
pub fn fetch(path: &str, px: u32, want: Want) -> Option<Image> {
    if crate::wpd_path::is_mtp_path(path) {
        return (want == Want::Thumb)
            .then(|| crate::wpd::fetch_thumbnail_by_path(path, px))
            .flatten();
    }
    if want == Want::Thumb {
        let ext = std::path::Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if crate::preview::kind_of(&ext) == crate::preview::Kind::Image {
            if let Some((width, height, pixels)) = crate::preview::load_image_data(path, px) {
                return Some(Image {
                    width,
                    height,
                    pixels,
                });
            }
        }
    }
    let wide = to_wide_z(path);
    let flags: SIIGBF = match want {
        Want::Thumb => SIIGBF_THUMBNAILONLY,
        Want::Icon => SIIGBF_ICONONLY,
    };
    let side = i32::try_from(px.clamp(16, 1024)).ok()?;
    // SAFETY: `wide` is NUL-terminated; COM is initialized on this thread.
    let hbmp = unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        factory.GetImage(SIZE { cx: side, cy: side }, flags).ok()?
    };
    let image = pixels_of(hbmp);
    // SAFETY: We own the bitmap the factory returned and delete it once.
    let _ = unsafe { DeleteObject(hbmp.into()) };
    image
}

/// Copies a 32-bit DIB section into premultiplied top-down BGRA.
fn pixels_of(hbmp: HBITMAP) -> Option<Image> {
    let mut bm = BITMAP::default();
    // SAFETY: `bm` is a correctly sized out struct for a bitmap handle.
    let got = unsafe {
        GetObjectW(
            hbmp.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut bm).cast()),
        )
    };
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight == 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    // SAFETY: A memory DC for GetDIBits; `pixels` holds `h` rows of `w * 4` bytes.
    let lines = unsafe {
        let dc = CreateCompatibleDC(None);
        let n = GetDIBits(
            dc,
            hbmp,
            0,
            h as u32,
            Some(pixels.as_mut_ptr().cast()),
            &raw mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        n
    };
    if lines == 0 {
        return None;
    }
    fix_alpha(&mut pixels);
    Some(Image {
        width: w as u32,
        height: h as u32,
        pixels,
    })
}

/// Shell bitmaps come opaque with alpha 0 (photos), premultiplied, or straight alpha (some
/// icons). Normalizes all three to premultiplied.
fn fix_alpha(px: &mut [u8]) {
    if px.chunks_exact(4).all(|p| p[3] == 0) {
        px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        return;
    }
    let straight = px
        .chunks_exact(4)
        .any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3]);
    if straight {
        for p in px.chunks_exact_mut(4) {
            let a = u16::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u16::from(*c) * a + 127) / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
#[path = "thumbs_tests.rs"]
mod tests;
