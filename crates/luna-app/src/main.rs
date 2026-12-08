//! Luna Explorer (native). Usage: `luna.exe [folder]` — opens the folder, or the Home page.
#![windows_subsystem = "windows"]

mod actionbar;
mod app;
mod columns;
mod ctxmenu;
mod display;
mod filter_ui;
mod grid;
mod group_view;
mod home;
mod i18n;
mod icons;
mod launcher;
mod layout;
mod miller;
mod model;
mod nav;
mod paint;
mod paint_rows;
mod perf;
mod popup_menu;
mod preview_font_view;
mod preview_hex_view;
mod preview_interact;
mod preview_md_view;
mod preview_media_ctl;
mod preview_media_view;
mod preview_pane;
mod preview_sign_view;
mod preview_ui_state;
mod preview_zip_view;
mod quicklook;
mod recycle;
mod scene;
mod selection;
mod settings_panel;
mod setup;
mod shortcuts;
mod sidebar;
mod tabstrip;
mod tasks_view;
mod textfield;
mod thumb_store;
mod tool_dup;
mod tool_extract;
mod tool_hub;
mod tool_imgconv;
mod tool_rename;
mod tool_ui;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    OnceLock,
};
use std::time::Instant;
use windows::core::w;
use windows::Win32::System::Ole::OleInitialize;

/// Ask hybrid-GPU drivers (NVIDIA Optimus / AMD PowerXpress) not to wake the discrete GPU.
#[no_mangle]
pub static NvOptimusEnablement: u32 = 0;
#[no_mangle]
pub static AmdPowerXpressRequestHighPerformance: i32 = 0;

static BENCH_START: OnceLock<(Instant, String)> = OnceLock::new();
static FIRST_COMMIT_LOGGED: AtomicBool = AtomicBool::new(false);
static ICONS_READY_LOGGED: AtomicBool = AtomicBool::new(false);
static BENCH_FIRST_GLYPHS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) fn bench_first_glyph() {
    if BENCH_START.get().is_some() && !FIRST_COMMIT_LOGGED.load(Ordering::Relaxed) {
        BENCH_FIRST_GLYPHS.fetch_add(1, Ordering::Relaxed);
    }
}

pub(crate) fn bench_take_first_glyphs() -> usize {
    BENCH_FIRST_GLYPHS.swap(0, Ordering::Relaxed)
}

fn bench_write(line: &str) {
    let Some((_, path)) = BENCH_START.get() else {
        return;
    };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = writeln!(f, "{line}");
    }
}

pub(crate) fn bench_mark(label: &str) {
    let Some((t0, _)) = BENCH_START.get() else {
        return;
    };
    if (label == "first_commit" && FIRST_COMMIT_LOGGED.swap(true, Ordering::Relaxed))
        || (label == "icons_ready" && ICONS_READY_LOGGED.swap(true, Ordering::Relaxed))
    {
        return;
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    bench_write(&format!("{label}={ms:.2}ms"));
}

pub(crate) fn bench_note(label: &str, value: &str) {
    let Some((t0, _)) = BENCH_START.get() else {
        return;
    };
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    bench_write(&format!("{label}={value} @{ms:.2}ms"));
}

pub(crate) struct BenchSpan {
    label: &'static str,
    started: Option<Instant>,
}

impl Drop for BenchSpan {
    fn drop(&mut self) {
        let Some(s) = self.started else { return };
        let Some((t0, _)) = BENCH_START.get() else {
            return;
        };
        let dur = s.elapsed().as_secs_f64() * 1000.0;
        let at = t0.elapsed().as_secs_f64() * 1000.0;
        bench_write(&format!("span_{}={dur:.2}ms @{at:.2}ms", self.label));
    }
}

pub(crate) fn bench_span(label: &'static str) -> BenchSpan {
    let started = BENCH_START
        .get()
        .filter(|_| {
            !FIRST_COMMIT_LOGGED.load(Ordering::Relaxed)
                || label.starts_with("listing_")
                || label.starts_with("post_")
        })
        .map(|_| Instant::now());
    BenchSpan { label, started }
}

fn main() {
    perf::init();
    if let Some(p) = std::env::var_os("LUNA_BENCH").filter(|v| !v.is_empty()) {
        let _ = BENCH_START.set((Instant::now(), p.to_string_lossy().into_owned()));
    }
    if std::env::args().nth(1).as_deref() == Some(luna_core::thumb_proc::HELPER_ARG) {
        luna_core::thumb_proc::serve();
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = setup::run(&args) {
        std::process::exit(code);
    }
    let at = args.iter().find_map(|a| app::parse_at(a));
    // Start DXGI/D3D11 (guessing monitor from `--at` or saved placement) and shell-icon
    // prewarming in parallel with COM init, window creation and prefs loading.
    let mut d3d_job = Some(luna_render::spawn_d3d_with_guess(move || {
        if let Some((x, y)) = at {
            return luna_render::monitor_from_point(x, y).0 as isize;
        }
        if let Some(rect) = luna_core::session::default_path()
            .as_deref()
            .map(luna_core::session::SessionState::load)
            .and_then(|s| s.window)
        {
            return luna_render::monitor_from_rect(rect.x, rect.y, rect.x + rect.w, rect.y + rect.h)
                .0 as isize;
        }
        luna_render::monitor_from_point(0, 0).0 as isize
    }));
    let mut icon_job = Some(icons::spawn_early());
    // SAFETY: Initializes OLE (COM STA plus drag and drop/clipboard) once on the UI thread.
    let _ = unsafe { OleInitialize(None) };
    if let Ok(exe) = std::env::current_exe() {
        luna_core::update::cleanup(&exe);
    }
    let launch_target = luna_core::shell_windows::resolve_launch_target(&args);
    let open_launcher = args.iter().any(|a| a == "--launcher");
    if !open_launcher
        && !args.iter().any(|a| a == "--new-window")
        && app::reveal_ctl::try_forward_launch(&launch_target)
    {
        return;
    }
    let (start, select, cli_explicit) = match launch_target {
        luna_core::shell_windows::LaunchTarget::DefaultHome => (home::HOME.to_owned(), None, false),
        luna_core::shell_windows::LaunchTarget::Folder(f) => (f, None, true),
        luna_core::shell_windows::LaunchTarget::SelectFile { dir, name } => (dir, Some(name), true),
    };
    let result = luna_ui::host::run(
        w!("LunaExplorerMain"),
        w!("Luna Explorer"),
        (1200.0, 780.0),
        move |hwnd, dpi| {
            app::App::new(
                hwnd,
                dpi,
                app::LaunchArgs {
                    start,
                    cli_explicit,
                    at,
                    open_launcher,
                    select,
                    d3d_job: d3d_job.take(),
                    icon_job: icon_job.take(),
                },
            )
        },
    );
    if let Err(e) = result {
        perf::flush_if_due(true);
        eprintln!("luna failed: {e}");
        std::process::exit(1);
    }
    perf::flush_if_due(true);
}

#[cfg(test)]
mod tests {
    use luna_core::shell_windows::{resolve_launch_target, LaunchTarget};

    #[test]
    fn picks_start_folder() {
        assert_eq!(
            resolve_launch_target(&["--flag".into()]),
            LaunchTarget::DefaultHome
        );
        assert_eq!(resolve_launch_target(&[]), LaunchTarget::DefaultHome);
    }
}
