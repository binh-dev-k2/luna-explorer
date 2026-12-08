//! Multi-threaded thumbnail and icon pipeline (`2..=4` background workers with
//! `THREAD_MODE_BACKGROUND_BEGIN`), generation-based cancellation on folder switch,
//! visible-first prioritization, pure-Rust DC/EXIF fast path, and per-worker sandboxed
//! helper process (`thumb_proc`) for third-party shell thumbnail handlers.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};

#[path = "thumb_fetch.rs"]
mod thumb_fetch;
pub use thumb_fetch::{fetch, fetch_box, pack_box, unpack_box};

/// Requests beyond this many are dropped, oldest first (they scrolled away long ago).
const MAX_QUEUE: usize = 64;
const MIN_CACHE_GEN_TIME: Duration = Duration::from_millis(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Thumb,
    Icon,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub key: String,
    pub path: String,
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
    Missing,
    Dropped,
}

#[allow(dead_code)]
enum Cmd {
    Batch(Vec<Request>),
    Retain(HashSet<String>),
    Clear,
}

struct Queued {
    gen: u64,
    req: Request,
}

struct SharedQueue {
    items: VecDeque<Queued>,
    gen: u64,
    closed: bool,
}

pub struct ThumbWorker {
    shared: Arc<(Mutex<SharedQueue>, Condvar)>,
    out_tx: Sender<(String, Outcome)>,
    notify: Arc<dyn Fn() + Send + Sync>,
    generation: Arc<AtomicU64>,
    threads: Vec<JoinHandle<()>>,
    pub disk: Arc<crate::thumb_cache::ThumbDiskConfig>,
}

struct BgPriorityGuard(bool);

impl BgPriorityGuard {
    fn enter() -> Self {
        // SAFETY: Sets calling worker thread into background CPU/IO priority until Drop.
        let ok =
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) }.is_ok();
        Self(ok)
    }
}

impl Drop for BgPriorityGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances THREAD_MODE_BACKGROUND_BEGIN on the same thread.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
        }
    }
}

impl ThumbWorker {
    pub fn start(
        helper: Option<std::path::PathBuf>,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> (Self, Receiver<(String, Outcome)>) {
        Self::start_with_config(helper, Arc::default(), notify)
    }

    pub fn start_with_config(
        helper: Option<std::path::PathBuf>,
        disk: Arc<crate::thumb_cache::ThumbDiskConfig>,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> (Self, Receiver<(String, Outcome)>) {
        let workers = std::thread::available_parallelism()
            .map_or(2, |n| n.get() / 4)
            .clamp(2, 4);
        let shared = Arc::new((
            Mutex::new(SharedQueue {
                items: VecDeque::new(),
                gen: 1,
                closed: false,
            }),
            Condvar::new(),
        ));
        let generation = Arc::new(AtomicU64::new(1));
        let (out_tx, out_rx) = channel();
        let notify_arc: Arc<dyn Fn() + Send + Sync> = Arc::new(notify);
        let cache_dir = crate::thumb_cache::default_dir();
        let last_notify = Arc::new(Mutex::new(Instant::now()));

        let mut threads = Vec::with_capacity(workers);
        for _ in 0..workers {
            let q = shared.clone();
            let gen_ref = generation.clone();
            let otx = out_tx.clone();
            let ncb = notify_arc.clone();
            let dw = disk.clone();
            let hpath = helper.clone();
            let cdir = cache_dir.clone();
            let lnot = last_notify.clone();
            threads.push(std::thread::spawn(move || {
                let _bg = BgPriorityGuard::enter();
                // SAFETY: Each worker owns its STA for COM/WIC/Shell factories.
                let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let mut h_proc = hpath.map(crate::thumb_proc::Helper::new);
                worker_loop(
                    &q,
                    &gen_ref,
                    &otx,
                    &*ncb,
                    &dw,
                    cdir.as_deref(),
                    &mut h_proc,
                    &lnot,
                );
                if init.is_ok() {
                    // SAFETY: Balances CoInitializeEx above.
                    unsafe { CoUninitialize() };
                }
            }));
        }
        (
            Self {
                shared,
                out_tx,
                notify: notify_arc,
                generation,
                threads,
                disk,
            },
            out_rx,
        )
    }

    pub fn request(&self, batch: Vec<Request>) {
        let mut dropped = Vec::new();
        if let Ok(mut g) = self.shared.0.lock() {
            let cur_gen = g.gen;
            for r in batch.into_iter().rev() {
                g.items.push_front(Queued {
                    gen: cur_gen,
                    req: r,
                });
            }
            while g.items.len() > MAX_QUEUE {
                if let Some(old) = g.items.pop_back() {
                    dropped.push(old.req);
                }
            }
            self.shared.1.notify_all();
        }
        if !dropped.is_empty() {
            for r in dropped {
                let _ = self.out_tx.send((r.key, Outcome::Dropped));
            }
            (self.notify)();
        }
    }

    pub fn clear(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut g) = self.shared.0.lock() {
            g.gen = self.generation.load(Ordering::Acquire);
            g.items.clear();
            self.shared.1.notify_all();
        }
    }

    pub fn retain_keys(&self, keep: HashSet<String>) {
        let mut dropped = Vec::new();
        if let Ok(mut g) = self.shared.0.lock() {
            let mut i = 0;
            while i < g.items.len() {
                if g.items[i].req.want != Want::Thumb || keep.contains(&g.items[i].req.key) {
                    i += 1;
                } else if let Some(q) = g.items.remove(i) {
                    dropped.push(q.req);
                }
            }
        }
        if !dropped.is_empty() {
            for r in dropped {
                let _ = self.out_tx.send((r.key, Outcome::Dropped));
            }
            (self.notify)();
        }
    }
}

impl Drop for ThumbWorker {
    fn drop(&mut self) {
        if let Ok(mut g) = self.shared.0.lock() {
            g.closed = true;
            g.items.clear();
            self.shared.1.notify_all();
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn worker_loop(
    shared: &(Mutex<SharedQueue>, Condvar),
    gen_atomic: &AtomicU64,
    out: &Sender<(String, Outcome)>,
    notify: &(dyn Fn() + Send + Sync),
    disk: &crate::thumb_cache::ThumbDiskConfig,
    cache_dir: Option<&std::path::Path>,
    helper: &mut Option<crate::thumb_proc::Helper>,
    last_notify: &Mutex<Instant>,
) {
    loop {
        let popped = {
            let Ok(mut g) = shared.0.lock() else { return };
            while g.items.is_empty() && !g.closed {
                g = match shared.1.wait(g) {
                    Ok(v) => v,
                    Err(_) => return,
                };
            }
            if g.closed {
                return;
            }
            g.items.pop_front()
        };
        let Some(job) = popped else { continue };
        if job.gen != gen_atomic.load(Ordering::Acquire) {
            continue;
        }
        let r = &job.req;
        let outcome = decode_one(r, job.gen, gen_atomic, disk, cache_dir, helper);
        if job.gen != gen_atomic.load(Ordering::Acquire) {
            continue;
        }
        if out.send((r.key.clone(), outcome)).is_err() {
            return;
        }
        let empty = shared.0.lock().map_or(true, |g| g.items.is_empty());
        let elapsed_ok = last_notify
            .lock()
            .map_or(true, |t| t.elapsed() >= Duration::from_millis(20));
        if empty || elapsed_ok {
            if let Ok(mut t) = last_notify.lock() {
                *t = Instant::now();
            }
            notify();
        }
    }
}

fn decode_one(
    r: &Request,
    job_gen: u64,
    gen_atomic: &AtomicU64,
    disk: &crate::thumb_cache::ThumbDiskConfig,
    cache_dir: Option<&std::path::Path>,
    helper: &mut Option<crate::thumb_proc::Helper>,
) -> Outcome {
    if r.want == Want::Thumb
        && crate::motw::is_blocked_internet_pdf(
            &r.path,
            disk.pdf_internet_thumbs.load(Ordering::Relaxed),
        )
    {
        return Outcome::Missing;
    }
    let use_disk = disk.enabled.load(Ordering::Relaxed);
    let stamp = (use_disk && r.want == Want::Thumb)
        .then(|| crate::thumb_cache::file_stamp(&r.path))
        .flatten();
    if let (true, Some(dir), Some((modified, file_size))) = (use_disk, cache_dir, stamp) {
        let key = crate::thumb_cache::ThumbKey {
            path: &r.path,
            modified,
            file_size,
            px: r.px,
            want: r.want,
        };
        if let Some(hit) = crate::thumb_cache::read_cached(dir, key) {
            return Outcome::Ready(hit);
        }
    }
    if job_gen != gen_atomic.load(Ordering::Acquire) {
        return Outcome::Dropped;
    }

    let t0 = Instant::now();
    let img = decode_fast_or_helper(r, helper);
    let elapsed = t0.elapsed();

    if job_gen != gen_atomic.load(Ordering::Acquire) {
        return Outcome::Dropped;
    }
    if let (Some(ref im), true, Some(dir), Some((modified, file_size))) =
        (&img, use_disk, cache_dir, stamp)
    {
        if elapsed >= MIN_CACHE_GEN_TIME {
            let key = crate::thumb_cache::ThumbKey {
                path: &r.path,
                modified,
                file_size,
                px: r.px,
                want: r.want,
            };
            crate::thumb_cache::write_cached(dir, key, im, disk);
        }
    }
    img.map_or(Outcome::Missing, Outcome::Ready)
}

fn decode_fast_or_helper(
    r: &Request,
    helper: &mut Option<crate::thumb_proc::Helper>,
) -> Option<Image> {
    if r.want == Want::Thumb && !crate::wpd_path::is_mtp_path(&r.path) {
        let (mw, mh) = unpack_box(r.px);
        let ext = std::path::Path::new(&r.path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if let Some((width, height, pixels)) =
            crate::embedded_thumb::try_extract_preview(&r.path, &ext, mw, mh)
        {
            return Some(Image {
                width,
                height,
                pixels,
            });
        }
        if matches!(ext.as_str(), "jpg" | "jpeg" | "jfif") {
            if let Some((width, height, pixels)) = crate::jpeg_dc::try_decode_dc(&r.path, mw, mh) {
                return Some(Image {
                    width,
                    height,
                    pixels,
                });
            }
        }
    }
    match helper.as_mut() {
        Some(h) => h.fetch(&r.path, r.px, r.want),
        None => fetch(&r.path, r.px, r.want),
    }
}

#[cfg(test)]
#[path = "thumbs_tests.rs"]
mod tests;
