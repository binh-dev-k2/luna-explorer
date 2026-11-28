//! Luna native M0 spike: a 100k-row virtual list drawn with Direct2D into DirectComposition
//! surfaces, scrolled by GPU transforms. Run with `--bench [report.txt]` to measure.
#![windows_subsystem = "windows"]

mod app;
mod bench;
mod data;
mod metrics;
mod paint;
mod scene;
mod theme;
mod viewport;
mod window;

use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let started = Instant::now();
    let bench = parse_bench_arg(std::env::args().skip(1)).map(bench::Bench::new);
    if let Err(e) = window::run(started, bench) {
        eprintln!("luna-spike failed: {e}");
        std::process::exit(1);
    }
}

/// `--bench` enables bench mode; an optional following argument is the report path.
fn parse_bench_arg(mut args: impl Iterator<Item = String>) -> Option<PathBuf> {
    while let Some(arg) = args.next() {
        if arg == "--bench" {
            let path = args.next().filter(|a| !a.starts_with("--"));
            return Some(path.map_or_else(|| PathBuf::from("luna-spike-bench.txt"), PathBuf::from));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::parse_bench_arg;
    use std::path::PathBuf;

    fn args(v: &[&str]) -> impl Iterator<Item = String> {
        v.iter()
            .map(|s| (*s).to_owned())
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn parses_bench_flag() {
        assert_eq!(parse_bench_arg(args(&[])), None);
        assert_eq!(
            parse_bench_arg(args(&["--bench"])),
            Some(PathBuf::from("luna-spike-bench.txt"))
        );
        assert_eq!(
            parse_bench_arg(args(&["--bench", "out.txt"])),
            Some(PathBuf::from("out.txt"))
        );
        assert_eq!(
            parse_bench_arg(args(&["--bench", "--x"])),
            Some(PathBuf::from("luna-spike-bench.txt"))
        );
    }
}
