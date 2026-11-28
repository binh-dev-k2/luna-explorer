//! `--bench` mode: warm up, scroll at high speed for 10 s, idle for 30 s, write a report, exit.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use luna_ui::metrics::{self, FrameStats};

const WARMUP: Duration = Duration::from_secs(2);
const SCROLL_FOR: Duration = Duration::from_secs(10);
const IDLE_FOR: Duration = Duration::from_secs(30);
/// Scroll speed in physical pixels per second (a hard "fling", ~6 rows per 144 Hz frame).
const SPEED_PX_PER_SEC: f32 = 24_000.0;

enum Phase {
    Warmup {
        until: Instant,
    },
    Scroll {
        until: Instant,
    },
    Idle {
        until: Instant,
        cpu0: Duration,
        wall0: Instant,
    },
    Done,
}

pub struct Bench {
    phase: Phase,
    out: PathBuf,
    stats: FrameStats,
    dir: f32,
}

impl Bench {
    pub fn new(out: PathBuf) -> Self {
        Self {
            phase: Phase::Warmup {
                until: Instant::now() + WARMUP,
            },
            out,
            stats: FrameStats::default(),
            dir: 1.0,
        }
    }

    pub fn is_scrolling(&self) -> bool {
        matches!(self.phase, Phase::Scroll { .. })
    }

    /// Next scroll offset, bouncing between the ends. Ends the scroll phase when time is up.
    pub fn next_offset(&mut self, offset: f32, max: f32, dt: f32) -> f32 {
        if let Phase::Scroll { until } = self.phase {
            if Instant::now() >= until {
                self.phase = Phase::Idle {
                    until: Instant::now() + IDLE_FOR,
                    cpu0: metrics::process_cpu_time(),
                    wall0: Instant::now(),
                };
                return offset;
            }
        }
        let mut next = offset + self.dir * SPEED_PX_PER_SEC * dt;
        if next >= max {
            next = max;
            self.dir = -1.0;
        } else if next <= 0.0 {
            next = 0.0;
            self.dir = 1.0;
        }
        next
    }

    pub fn record(&mut self, now: Instant, cpu: Duration, rows: usize) {
        if self.is_scrolling() {
            self.stats.record(now, cpu, rows);
        }
    }

    /// Advances time-based phases. Returns `true` when the bench finished and the app should exit.
    pub fn poll(&mut self, refresh: u32, startup_ms: Option<f32>, software: bool) -> bool {
        let now = Instant::now();
        match self.phase {
            Phase::Warmup { until } if now >= until => {
                self.stats.clear();
                self.phase = Phase::Scroll {
                    until: now + SCROLL_FOR,
                };
                false
            }
            Phase::Idle { until, cpu0, wall0 } if now >= until => {
                let idle_cpu = metrics::cpu_percent(cpu0, metrics::process_cpu_time(), now - wall0);
                let report = self.report(refresh, startup_ms, software, idle_cpu);
                if let Err(e) = std::fs::write(&self.out, report) {
                    eprintln!(
                        "luna-spike: cannot write bench report {}: {e}",
                        self.out.display()
                    );
                }
                self.phase = Phase::Done;
                true
            }
            Phase::Done => true,
            _ => false,
        }
    }

    fn report(
        &self,
        refresh: u32,
        startup_ms: Option<f32>,
        software: bool,
        idle_cpu: f32,
    ) -> String {
        let s = &self.stats;
        let exe_kib = std::env::current_exe()
            .and_then(std::fs::metadata)
            .map_or(0, |m| m.len() / 1024);
        [
            "Luna native M0 bench".to_owned(),
            format!(
                "renderer            : {}",
                if software {
                    "WARP (software)"
                } else {
                    "hardware GPU"
                }
            ),
            format!("display refresh     : {refresh} Hz"),
            format!("startup to 1st frame: {:.0} ms", startup_ms.unwrap_or(0.0)),
            format!(
                "scroll speed        : {SPEED_PX_PER_SEC:.0} px/s for {} s",
                SCROLL_FOR.as_secs()
            ),
            format!("frames              : {}", s.frames()),
            format!(
                "fps avg / min       : {:.1} / {:.1}",
                s.avg_fps(),
                s.min_fps()
            ),
            format!("dropped (>1.5 vsync): {}", s.dropped(refresh)),
            format!(
                "frame cpu avg / p99 : {:.3} / {:.3} ms",
                s.cpu_avg_ms(),
                s.cpu_p99_ms()
            ),
            format!("rows painted/frame  : {:.2}", s.rows_avg()),
            format!("idle cpu ({}s)      : {idle_cpu:.3} %", IDLE_FOR.as_secs()),
            format!("private RAM (end)   : {:.1} MiB", metrics::private_mib()),
            format!("exe size            : {exe_kib} KiB"),
            String::new(),
        ]
        .join("\n")
    }
}
