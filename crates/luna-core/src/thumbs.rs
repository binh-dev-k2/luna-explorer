//! Thumbnails and per-file icons from the shell (`IShellItemImageFactory`), produced on one
//! background STA thread. The shell's thumbnail cache does the heavy lifting; the newest
//! requests (what is on screen now) are served first and the queue is bounded.

use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

#[path = "thumb_fetch.rs"]
mod thumb_fetch;
#[cfg(test)]
use thumb_fetch::fix_alpha;
pub use thumb_fetch::{fetch, fetch_box, pack_box, unpack_box};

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
    Retain(HashSet<String>),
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

    /// Cancels queued `Want::Thumb` requests not in `keep` (e.g. scrolled away).
    pub fn retain_keys(&self, keep: HashSet<String>) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Cmd::Retain(keep));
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
        Cmd::Retain(keep) => {
            let mut dropped = Vec::new();
            let mut i = 0;
            while i < queue.len() {
                if queue[i].want != Want::Thumb || keep.contains(&queue[i].key) {
                    i += 1;
                } else if let Some(r) = queue.remove(i) {
                    dropped.push(r);
                }
            }
            dropped
        }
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

#[cfg(test)]
#[path = "thumbs_tests.rs"]
mod tests;
