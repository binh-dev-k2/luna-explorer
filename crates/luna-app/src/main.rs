//! Luna Explorer (native). Usage: `luna.exe [folder]` — opens the folder, or the Home page.
#![windows_subsystem = "windows"]

mod actionbar;
mod app;
mod columns;
mod ctxmenu;
mod display;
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
mod popup_menu;
mod preview_pane;
mod quicklook;
mod recycle;
mod scene;
mod selection;
mod settings_panel;
mod setup;
mod shortcuts;
mod sidebar;
mod tabstrip;
mod textfield;
mod thumb_store;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    OnceLock,
};
use std::time::Instant;
use windows::core::w;
use windows::Win32::System::Ole::OleInitialize;

static BENCH_START: OnceLock<(Instant, String)> = OnceLock::new();
static FIRST_COMMIT_LOGGED: AtomicBool = AtomicBool::new(false);

pub(crate) fn bench_mark(label: &str) {
    let Some((t0, path)) = BENCH_START.get() else {
        return;
    };
    if label == "first_commit" && FIRST_COMMIT_LOGGED.swap(true, Ordering::Relaxed) {
        return;
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = writeln!(f, "{label}={ms:.2}ms");
    }
}

fn main() {
    if let Some(p) = std::env::var_os("LUNA_BENCH").filter(|v| !v.is_empty()) {
        let _ = BENCH_START.set((Instant::now(), p.to_string_lossy().into_owned()));
    }
    if std::env::args().nth(1).as_deref() == Some(luna_core::thumb_proc::HELPER_ARG) {
        luna_core::thumb_proc::serve();
        return;
    }
    // SAFETY: Initializes OLE (COM STA plus drag and drop/clipboard) once on the UI thread.
    let _ = unsafe { OleInitialize(None) };
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = setup::run(&args) {
        std::process::exit(code);
    }
    if let Ok(exe) = std::env::current_exe() {
        luna_core::update::cleanup(&exe);
    }
    let (start, select) = match luna_core::shell_windows::resolve_launch_target(&args) {
        luna_core::shell_windows::LaunchTarget::DefaultHome => (home::HOME.to_owned(), None),
        luna_core::shell_windows::LaunchTarget::Folder(f) => (f, None),
        luna_core::shell_windows::LaunchTarget::SelectFile { dir, name } => (dir, Some(name)),
    };
    let at = args.iter().find_map(|a| app::parse_at(a));
    let open_launcher = args.iter().any(|a| a == "--launcher");
    let result = luna_ui::host::run(
        w!("LunaExplorerMain"),
        w!("Luna Explorer"),
        (1200.0, 780.0),
        |hwnd, dpi| app::App::new(hwnd, dpi, start, at, open_launcher, select),
    );
    if let Err(e) = result {
        eprintln!("luna failed: {e}");
        std::process::exit(1);
    }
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
