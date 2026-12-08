//! Background fixed benchmark suite in `D:\tmp\luna_bench_data` triggered from Settings.

use std::ffi::c_void;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use luna_core::ntfs_store::SearchIndex;
use luna_core::search_query::{search_index_entries, SearchQuery};
use luna_core::thumb_cache::{encode_jpeg_q85, ThumbDiskConfig};
use luna_core::thumbs::{Outcome, Request, ThumbWorker, Want};
use luna_core::{stream_dir, CancelToken};
use std::sync::Arc;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_BENCH_DONE: u32 = WM_APP + 35;

#[derive(Clone, Debug, Default)]
pub struct BenchReport {
    pub dir_1k_ms: f64,
    pub dir_10k_ms: f64,
    pub dir_100k_ms: f64,
    pub thumbs_100_ms: f64,
    pub index_search_ms: f64,
    pub index_hits: usize,
    pub error: Option<String>,
}

pub enum BenchMsg {
    Progress(&'static str),
    Done(BenchReport),
}

pub struct BenchState {
    pub running: bool,
    pub status: String,
    pub report: Option<BenchReport>,
    cancel: Option<CancelToken>,
    tx: Sender<BenchMsg>,
    rx: Receiver<BenchMsg>,
}

impl Default for BenchState {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            running: false,
            status: String::new(),
            report: None,
            cancel: None,
            tx,
            rx,
        }
    }
}

impl BenchState {
    pub fn start(&mut self, index: SearchIndex, hwnd: HWND) {
        if self.running {
            return;
        }
        let cancel = CancelToken::default();
        self.cancel = Some(cancel.clone());
        self.running = true;
        self.status = "Preparing benchmark fixtures in D:\\tmp\\luna_bench_data...".to_owned();
        let tx = self.tx.clone();
        let hwnd_raw = hwnd.0 as usize;
        std::thread::spawn(move || {
            let post = || {
                let owner = HWND(hwnd_raw as *mut c_void);
                // SAFETY: Notifies UI window from background worker.
                let _ = unsafe { PostMessageW(Some(owner), WM_BENCH_DONE, WPARAM(0), LPARAM(0)) };
            };
            let report = run_suite(&index, &cancel, |msg| {
                let _ = tx.send(BenchMsg::Progress(msg));
                post();
            });
            let _ = tx.send(BenchMsg::Done(report));
            post();
        });
    }

    pub fn stop(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.cancel();
        }
        self.running = false;
        self.status = "Cancelled".to_owned();
    }

    pub fn drain(&mut self) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.rx.try_recv() {
            changed = true;
            match msg {
                BenchMsg::Progress(s) => self.status = s.to_owned(),
                BenchMsg::Done(r) => {
                    self.running = false;
                    self.cancel = None;
                    self.status = if let Some(ref e) = r.error {
                        e.clone()
                    } else {
                        "Completed".to_owned()
                    };
                    self.report = Some(r);
                }
            }
        }
        changed
    }
}

fn bench_root() -> PathBuf {
    let base = if Path::new(r"D:\tmp").exists() {
        PathBuf::from(r"D:\tmp")
    } else {
        std::env::temp_dir()
    };
    base.join("luna_bench_data")
}

fn ensure_empty_files(dir: &Path, count: usize, cancel: &CancelToken) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let existing = fs::read_dir(dir)?.count();
    if existing >= count {
        return Ok(());
    }
    for i in existing..count {
        if (i & 255) == 0 && cancel.is_cancelled() {
            break;
        }
        let p = dir.join(format!("f_{i:06}.txt"));
        if !p.exists() {
            let _ = File::create(p)?;
        }
    }
    Ok(())
}

fn ensure_jpegs(dir: &Path, count: usize, cancel: &CancelToken) -> std::io::Result<Vec<String>> {
    fs::create_dir_all(dir)?;
    let sample = dir.join("img_000.jpg");
    if !sample.exists() {
        let (w, h) = (800u32, 600u32);
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for (idx, px) in bgra.chunks_exact_mut(4).enumerate() {
            let p = idx % (w as usize);
            px[0] = (p & 255) as u8;
            px[1] = ((idx / w as usize) & 255) as u8;
            px[2] = 180;
            px[3] = 255;
        }
        let jpg = encode_jpeg_q85(w, h, &bgra)
            .ok_or_else(|| std::io::Error::other("JPEG fixture encode failed"))?;
        fs::write(&sample, &jpg)?;
    }
    let bytes = fs::read(&sample)?;
    let mut paths = Vec::with_capacity(count);
    for i in 0..count {
        if cancel.is_cancelled() {
            break;
        }
        let p = dir.join(format!("img_{i:03}.jpg"));
        if !p.exists() {
            fs::write(&p, &bytes)?;
        }
        paths.push(p.to_string_lossy().into_owned());
    }
    Ok(paths)
}

fn time_open_dir(dir: &Path, cancel: &CancelToken) -> Result<f64, String> {
    let s = dir.to_string_lossy().into_owned();
    let t0 = Instant::now();
    stream_dir(&s, 512, cancel, |_, _| {}).map_err(|e| e.to_string())?;
    Ok(t0.elapsed().as_secs_f64() * 1000.0)
}

fn time_thumbs(paths: &[String], cancel: &CancelToken) -> f64 {
    let t0 = Instant::now();
    let cfg = Arc::new(ThumbDiskConfig::default());
    cfg.enabled
        .store(false, std::sync::atomic::Ordering::Relaxed);
    let (worker, rx) = ThumbWorker::start_with_config(None, cfg, || {});
    let mut ready_or_miss = 0usize;
    let mut idx = 0usize;
    let mut in_flight = 0usize;
    let deadline = Instant::now() + Duration::from_secs(30);
    while ready_or_miss < paths.len() && Instant::now() < deadline && !cancel.is_cancelled() {
        if idx < paths.len() && in_flight < 32 {
            let end = (idx + 32).min(paths.len());
            let batch: Vec<Request> = paths[idx..end]
                .iter()
                .map(|p| Request {
                    key: p.clone(),
                    path: p.clone(),
                    px: 128,
                    want: Want::Thumb,
                })
                .collect();
            in_flight += batch.len();
            worker.request(batch);
            idx = end;
        }
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok((_, Outcome::Ready(_) | Outcome::Missing | Outcome::Dropped)) => {
                ready_or_miss += 1;
                in_flight = in_flight.saturating_sub(1);
            }
            Err(_) => {}
        }
    }
    t0.elapsed().as_secs_f64() * 1000.0
}

fn run_suite(
    index: &SearchIndex,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(&'static str),
) -> BenchReport {
    let root = bench_root();
    let mut rep = BenchReport::default();
    let (d1, d10, d100, dj) = (
        root.join("dir_1k"),
        root.join("dir_10k"),
        root.join("dir_100k"),
        root.join("thumbs_100"),
    );
    for (msg, dir, n) in [
        ("Creating/checking 1k folder...", &d1, 1_000usize),
        ("Creating/checking 10k folder...", &d10, 10_000),
        ("Creating/checking 100k folder...", &d100, 100_000),
    ] {
        on_progress(msg);
        if let Err(e) = ensure_empty_files(dir, n, cancel) {
            rep.error = Some(e.to_string());
            return rep;
        }
        if cancel.is_cancelled() {
            rep.error = Some("Cancelled".into());
            return rep;
        }
    }
    on_progress("Benchmarking folder listing (1k / 10k / 100k)...");
    rep.dir_1k_ms = match time_open_dir(&d1, cancel) {
        Ok(ms) => ms,
        Err(e) => {
            rep.error = Some(e);
            return rep;
        }
    };
    rep.dir_10k_ms = match time_open_dir(&d10, cancel) {
        Ok(ms) => ms,
        Err(e) => {
            rep.error = Some(e);
            return rep;
        }
    };
    rep.dir_100k_ms = match time_open_dir(&d100, cancel) {
        Ok(ms) => ms,
        Err(e) => {
            rep.error = Some(e);
            return rep;
        }
    };

    on_progress("Benchmarking 100 JPEG thumbnails...");
    match ensure_jpegs(&dj, 100, cancel) {
        Ok(paths) if !cancel.is_cancelled() => {
            rep.thumbs_100_ms = time_thumbs(&paths, cancel);
        }
        Ok(_) => {
            rep.error = Some("Cancelled".into());
            return rep;
        }
        Err(e) => {
            rep.error = Some(e.to_string());
            return rep;
        }
    }

    on_progress("Benchmarking SoA index search...");
    let Ok(q) = SearchQuery::parse("*.dll") else {
        return rep;
    };
    let t0 = Instant::now();
    let mut hits = 0usize;
    search_index_entries(index, &q, false, 5000, cancel, |batch, _| {
        hits += batch.len();
    });
    rep.index_search_ms = t0.elapsed().as_secs_f64() * 1000.0;
    rep.index_hits = hits;
    rep
}

#[cfg(test)]
mod tests {
    use super::ensure_empty_files;
    use luna_core::CancelToken;

    #[test]
    fn prepares_fixture_folder_idempotently() {
        let dir = tempfile::tempdir().unwrap();
        let c = CancelToken::default();
        ensure_empty_files(dir.path(), 50, &c).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 50);
        ensure_empty_files(dir.path(), 50, &c).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 50);
    }
}
