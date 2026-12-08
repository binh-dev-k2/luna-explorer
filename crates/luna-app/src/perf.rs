//! Per-second live performance logger enabled by `LUNA_PERF=1` (or `LUNA_PERF=<log_path>`).
//! Logs `render/s`, `commit/s`, `rows/s`, `thumbs/s`, `busy_ms/s`, and active GPU adapter.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

struct PerfState {
    log_path: Option<PathBuf>,
    window_start: Instant,
    renders: u64,
    commits: u64,
    rows: u64,
    thumbs: u64,
    busy_ns: u64,
    adapter: String,
}

static PERF: OnceLock<Mutex<PerfState>> = OnceLock::new();

pub fn init() {
    let Some(val) = std::env::var_os("LUNA_PERF").filter(|v| !v.is_empty() && v != "0") else {
        return;
    };
    let s = val.to_string_lossy();
    let log_path = if s == "1" {
        luna_core::settings::data_dir().map(|d| d.join("perf.log"))
    } else {
        Some(PathBuf::from(s.as_ref()))
    };
    if let Some(ref p) = log_path {
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(p, "");
    }
    let _ = PERF.set(Mutex::new(PerfState {
        log_path,
        window_start: Instant::now(),
        renders: 0,
        commits: 0,
        rows: 0,
        thumbs: 0,
        busy_ns: 0,
        adapter: String::new(),
    }));
}

pub fn enabled() -> bool {
    PERF.get().is_some()
}

pub fn log_note(msg: &str) {
    let Some(lock) = PERF.get() else {
        return;
    };
    let path = lock.lock().ok().and_then(|g| g.log_path.clone());
    eprintln!("{msg}");
    if let Some(p) = path {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{msg}");
        }
    }
}

pub fn set_adapter(name: &str) {
    let switched = if let Some(lock) = PERF.get() {
        if let Ok(mut g) = lock.lock() {
            let prev = if !g.adapter.is_empty() && g.adapter != name {
                Some(g.adapter.clone())
            } else {
                None
            };
            g.adapter = name.to_owned();
            prev
        } else {
            None
        }
    } else {
        None
    };
    if let Some(old) = switched {
        log_note(&format!("[perf] gpu_switch from=\"{old}\" to=\"{name}\""));
    }
}

pub fn record_render() {
    if let Some(lock) = PERF.get() {
        if let Ok(mut g) = lock.lock() {
            g.renders += 1;
        }
    }
}

pub fn record_commit() {
    if let Some(lock) = PERF.get() {
        if let Ok(mut g) = lock.lock() {
            g.commits += 1;
        }
    }
}

pub fn record_rows(count: usize) {
    if count == 0 {
        return;
    }
    if let Some(lock) = PERF.get() {
        if let Ok(mut g) = lock.lock() {
            g.rows += count as u64;
        }
    }
}

pub fn record_thumbs(count: usize) {
    if count == 0 {
        return;
    }
    if let Some(lock) = PERF.get() {
        if let Ok(mut g) = lock.lock() {
            g.thumbs += count as u64;
        }
    }
}

pub struct BusySpan(Option<Instant>);

impl Drop for BusySpan {
    fn drop(&mut self) {
        let Some(t0) = self.0 else { return };
        if let Some(lock) = PERF.get() {
            if let Ok(mut g) = lock.lock() {
                g.busy_ns += t0.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
            }
        }
    }
}

pub fn busy_span() -> BusySpan {
    BusySpan(PERF.get().map(|_| Instant::now()))
}

pub fn flush_if_due(force: bool) {
    let Some(lock) = PERF.get() else {
        return;
    };
    let line = {
        let Ok(mut g) = lock.lock() else {
            return;
        };
        let dt = g.window_start.elapsed().as_secs_f64();
        if !force && dt < 1.0 {
            return;
        }
        let secs = dt.max(0.001);
        let line = format!(
            "[perf] render/s={:.1} commit/s={:.1} rows/s={:.1} thumbs/s={:.1} busy_ms/s={:.1} adapter=\"{}\"",
            g.renders as f64 / secs,
            g.commits as f64 / secs,
            g.rows as f64 / secs,
            g.thumbs as f64 / secs,
            (g.busy_ns as f64 / 1_000_000.0) / secs,
            g.adapter,
        );
        let path = g.log_path.clone();
        g.window_start = Instant::now();
        g.renders = 0;
        g.commits = 0;
        g.rows = 0;
        g.thumbs = 0;
        g.busy_ns = 0;
        (line, path)
    };
    eprintln!("{}", line.0);
    if let Some(p) = line.1 {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{}", line.0);
        }
    }
}
