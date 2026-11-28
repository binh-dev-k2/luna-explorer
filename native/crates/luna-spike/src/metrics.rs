//! Frame timing, process memory/CPU sampling and the `--bench` report.

use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

/// Rolling statistics about rendered frames.
#[derive(Default)]
pub struct FrameStats {
    intervals_ms: Vec<f32>,
    cpu_ms: Vec<f32>,
    rows: Vec<usize>,
    last_present: Option<Instant>,
}

impl FrameStats {
    /// Records one presented frame: `cpu` is the time spent building it, `rows` rows painted.
    pub fn record(&mut self, now: Instant, cpu: Duration, rows: usize) {
        if let Some(prev) = self.last_present {
            self.intervals_ms.push((now - prev).as_secs_f32() * 1000.0);
        }
        self.last_present = Some(now);
        self.cpu_ms.push(cpu.as_secs_f32() * 1000.0);
        self.rows.push(rows);
    }

    /// Forget the previous present time (call when an animation starts after idling).
    pub fn break_sequence(&mut self) {
        self.last_present = None;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn frames(&self) -> usize {
        self.cpu_ms.len()
    }

    /// Frames per second over the recorded intervals (0 when unknown).
    pub fn avg_fps(&self) -> f32 {
        let total: f32 = self.intervals_ms.iter().sum();
        if total > 0.0 {
            self.intervals_ms.len() as f32 * 1000.0 / total
        } else {
            0.0
        }
    }

    /// Lowest instantaneous FPS (from the longest frame interval).
    pub fn min_fps(&self) -> f32 {
        self.intervals_ms
            .iter()
            .copied()
            .fold(0.0_f32, f32::max)
            .recip()
            * 1000.0
    }

    /// Frames that took longer than 1.5 refresh periods.
    pub fn dropped(&self, refresh_hz: u32) -> usize {
        let budget = 1500.0 / refresh_hz.max(1) as f32;
        self.intervals_ms.iter().filter(|&&ms| ms > budget).count()
    }

    pub fn cpu_avg_ms(&self) -> f32 {
        mean(&self.cpu_ms)
    }

    pub fn cpu_p99_ms(&self) -> f32 {
        percentile(&self.cpu_ms, 0.99)
    }

    pub fn rows_avg(&self) -> f32 {
        if self.rows.is_empty() {
            return 0.0;
        }
        self.rows.iter().sum::<usize>() as f32 / self.rows.len() as f32
    }
}

fn mean(v: &[f32]) -> f32 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f32>() / v.len() as f32
    }
}

fn percentile(v: &[f32], q: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut sorted = v.to_vec();
    sorted.sort_by(f32::total_cmp);
    let idx = ((sorted.len() - 1) as f32 * q).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

/// Private bytes of this process in MiB.
pub fn private_mib() -> f32 {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: The EX struct starts with the base struct layout; `cb` tells the API its size.
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            counters.cb,
        )
    };
    if ok.is_err() {
        return 0.0;
    }
    counters.PrivateUsage as f32 / (1024.0 * 1024.0)
}

/// Total user + kernel CPU time consumed by this process so far.
pub fn process_cpu_time() -> Duration {
    let (mut c, mut e, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: All out-pointers reference locals.
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &raw mut c,
            &raw mut e,
            &raw mut k,
            &raw mut u,
        )
    };
    if ok.is_err() {
        return Duration::ZERO;
    }
    let to_100ns = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Duration::from_nanos((to_100ns(k) + to_100ns(u)) * 100)
}

/// Refresh rate of the primary display (Hz), 60 when unknown.
pub fn refresh_hz() -> u32 {
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: `mode` is a properly sized local DEVMODEW.
    let ok = unsafe { EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &raw mut mode) };
    if ok.as_bool() && mode.dmDisplayFrequency > 1 {
        mode.dmDisplayFrequency
    } else {
        60
    }
}

/// CPU usage (% of all logical cores) between two samples.
pub fn cpu_percent(cpu_before: Duration, cpu_after: Duration, wall: Duration) -> f32 {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
    let used = cpu_after.saturating_sub(cpu_before).as_secs_f32();
    let wall = wall.as_secs_f32().max(1e-6);
    used / wall / cores * 100.0
}

#[cfg(test)]
mod tests {
    use super::{cpu_percent, percentile, FrameStats};
    use std::time::{Duration, Instant};

    #[test]
    fn computes_fps_and_drops() {
        let mut s = FrameStats::default();
        let mut t = Instant::now();
        for i in 0..10u64 {
            t += Duration::from_millis(if i == 5 { 27 } else { 7 });
            s.record(t, Duration::from_micros(800), 2);
        }
        assert_eq!(s.frames(), 10);
        assert!(s.avg_fps() > 50.0);
        assert!(s.min_fps() < 40.0);
        assert_eq!(s.dropped(144), 1);
        assert!((s.cpu_avg_ms() - 0.8).abs() < 1e-3);
        assert_eq!(s.rows_avg(), 2.0);
    }

    #[test]
    fn percentile_and_cpu_percent() {
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0, 100.0], 0.99), 100.0);
        assert_eq!(percentile(&[], 0.5), 0.0);
        let p = cpu_percent(Duration::ZERO, Duration::ZERO, Duration::from_secs(1));
        assert_eq!(p, 0.0);
    }
}
