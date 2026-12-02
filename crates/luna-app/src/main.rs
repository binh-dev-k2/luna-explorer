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

use windows::core::w;
use windows::Win32::System::Ole::OleInitialize;

fn main() {
    if std::env::args().nth(1).as_deref() == Some(luna_core::thumb_proc::HELPER_ARG) {
        luna_core::thumb_proc::serve();
        return;
    }
    // SAFETY: Initializes OLE (COM STA plus drag and drop/clipboard) once on the UI thread.
    let _ = unsafe { OleInitialize(None) };
    if let Some(code) = setup::run(std::env::args().nth(1).as_deref()) {
        std::process::exit(code);
    }
    if let Ok(exe) = std::env::current_exe() {
        luna_core::update::cleanup(&exe);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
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
