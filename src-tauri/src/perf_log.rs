use std::fs::{create_dir_all, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, GetProcessIoCounters, GetProcessTimes, GetThreadTimes,
    IO_COUNTERS,
};

struct PerfLogger {
    started_at: Instant,
    writer: Mutex<BufWriter<File>>,
}

static LOGGER: OnceLock<Option<PerfLogger>> = OnceLock::new();

fn log_file_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Luna Explorer")
        .join("logs")
        .join("perf.log")
}

fn open_logger() -> Option<PerfLogger> {
    if std::env::var("LUNA_PERF_LOG").ok().as_deref() != Some("1") {
        return None;
    }
    let path = log_file_path();
    let parent = path.parent()?;
    create_dir_all(parent).ok()?;
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok()?;
    Some(PerfLogger {
        started_at: Instant::now(),
        writer: Mutex::new(BufWriter::new(file)),
    })
}

fn logger() -> Option<&'static PerfLogger> {
    LOGGER.get_or_init(open_logger).as_ref()
}

fn filetime_to_us(kt: FILETIME, ut: FILETIME) -> u64 {
    let k = (u64::from(kt.dwHighDateTime) << 32) | u64::from(kt.dwLowDateTime);
    let u = (u64::from(ut.dwHighDateTime) << 32) | u64::from(ut.dwLowDateTime);
    k.saturating_add(u) / 10
}

fn process_io_bytes() -> (u64, u64) {
    let mut io = IO_COUNTERS::default();
    // SAFETY: `GetCurrentProcess` returns a valid pseudo-handle and `io` is stack-allocated.
    let ok = unsafe { GetProcessIoCounters(GetCurrentProcess(), &raw mut io) }.is_ok();
    if ok {
        (io.ReadTransferCount, io.WriteTransferCount)
    } else {
        (0, 0)
    }
}

fn process_cpu_us() -> u64 {
    let (mut c, mut e, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: `GetCurrentProcess` is always valid and all four `FILETIME` pointers are stack-allocated.
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &raw mut c,
            &raw mut e,
            &raw mut k,
            &raw mut u,
        )
    }
    .is_ok()
    {
        filetime_to_us(k, u)
    } else {
        0
    }
}

fn thread_cpu_us() -> u64 {
    let (mut c, mut e, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: `GetCurrentThread` is always valid and all four `FILETIME` pointers are stack-allocated.
    if unsafe {
        GetThreadTimes(
            GetCurrentThread(),
            &raw mut c,
            &raw mut e,
            &raw mut k,
            &raw mut u,
        )
    }
    .is_ok()
    {
        filetime_to_us(k, u)
    } else {
        0
    }
}

fn write_line(line: &str) {
    let Some(l) = logger() else { return };
    let mut guard = l.writer.lock().unwrap_or_else(|p| p.into_inner());
    let _ = writeln!(guard, "{line}");
    let _ = guard.flush();
}

/// Initializes the opt-in performance logger when `LUNA_PERF_LOG=1` is set.
pub fn init() {
    if logger().is_some() {
        log_event(
            "app_start",
            &format!(
                "pid={} is_release={}",
                std::process::id(),
                !cfg!(debug_assertions)
            ),
        );
    }
}

/// Returns `true` when `LUNA_PERF_LOG=1` initialized the log file.
pub fn enabled() -> bool {
    logger().is_some()
}

/// Logs an instant performance event with cumulative process CPU and I/O counters.
pub fn log_event(op: &'static str, details: &str) {
    let Some(l) = logger() else { return };
    let t_ms = l.started_at.elapsed().as_millis() as u64;
    let (io_r, io_w) = process_io_bytes();
    let cpu_ms = process_cpu_us() as f64 / 1000.0;
    let suffix = if details.is_empty() {
        String::new()
    } else {
        format!(" {details}")
    };
    write_line(&format!(
        "t={t_ms}ms op={op} proc_cpu_ms={cpu_ms:.1} proc_io_read={io_r} proc_io_write={io_w}{suffix}"
    ));
}

/// Scoped performance span capturing elapsed time, thread/process CPU, and process I/O deltas.
pub struct PerfSpan {
    op: &'static str,
    started: Instant,
    t_start_ms: u64,
    proc_io_start: (u64, u64),
    proc_cpu_start: u64,
    thread_cpu_start: u64,
    active: bool,
}

impl PerfSpan {
    /// Starts a scoped span when `LUNA_PERF_LOG=1` is active (no-op otherwise).
    pub fn start(op: &'static str) -> Self {
        let Some(l) = logger() else {
            return Self {
                op,
                started: Instant::now(),
                t_start_ms: 0,
                proc_io_start: (0, 0),
                proc_cpu_start: 0,
                thread_cpu_start: 0,
                active: false,
            };
        };
        Self {
            op,
            started: Instant::now(),
            t_start_ms: l.started_at.elapsed().as_millis() as u64,
            proc_io_start: process_io_bytes(),
            proc_cpu_start: process_cpu_us(),
            thread_cpu_start: thread_cpu_us(),
            active: true,
        }
    }

    /// Completes the span and flushes its summary line to `perf.log`.
    pub fn finish(self, details: &str) {
        if !self.active {
            return;
        }
        let dur_ms = self.started.elapsed().as_millis() as u64;
        let thr_ms = thread_cpu_us().saturating_sub(self.thread_cpu_start) as f64 / 1000.0;
        let proc_ms = process_cpu_us().saturating_sub(self.proc_cpu_start) as f64 / 1000.0;
        let (io_r_end, io_w_end) = process_io_bytes();
        let io_r = io_r_end.saturating_sub(self.proc_io_start.0);
        let io_w = io_w_end.saturating_sub(self.proc_io_start.1);
        let suffix = if details.is_empty() {
            String::new()
        } else {
            format!(" {details}")
        };
        write_line(&format!(
            "t={}ms op={} dur_ms={} cpu_ms={thr_ms:.1} proc_cpu_ms={proc_ms:.1} io_read={io_r} io_write={io_w}{suffix}",
            self.t_start_ms, self.op, dur_ms
        ));
    }
}
