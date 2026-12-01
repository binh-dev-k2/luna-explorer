//! Luna Explorer (native). Usage: `luna.exe [folder]` — opens the folder, or the Home page.
#![windows_subsystem = "windows"]

mod app;
mod columns;
mod ctxmenu;
mod display;
mod grid;
mod home;
mod i18n;
mod icons;
mod launcher;
mod layout;
mod model;
mod nav;
mod paint;
mod paint_rows;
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
    let start = start_folder(args.iter().find(|a| !a.starts_with("--")).cloned());
    let at = args.iter().find_map(|a| app::parse_at(a));
    let result = luna_ui::host::run(
        w!("LunaExplorerMain"),
        w!("Luna Explorer"),
        (1200.0, 780.0),
        |hwnd, dpi| app::App::new(hwnd, dpi, start, at),
    );
    if let Err(e) = result {
        eprintln!("luna failed: {e}");
        std::process::exit(1);
    }
}

/// First CLI argument if given, otherwise the Home page.
fn start_folder(arg: Option<String>) -> String {
    arg.filter(|a| !a.trim().is_empty() && !a.starts_with("--"))
        .unwrap_or_else(|| home::HOME.to_owned())
}

#[cfg(test)]
mod tests {
    use super::start_folder;
    use crate::home::HOME;

    #[test]
    fn picks_start_folder() {
        assert_eq!(start_folder(Some(r"D:\x".into())), r"D:\x");
        assert_eq!(start_folder(Some("--flag".into())), HOME);
        assert_eq!(start_folder(None), HOME);
    }
}
