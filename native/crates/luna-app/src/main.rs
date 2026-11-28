//! Luna Explorer (native). Usage: `luna.exe [folder]` — opens the folder, or the Home page.
#![windows_subsystem = "windows"]

mod app;
mod grid;
mod home;
mod icons;
mod layout;
mod model;
mod nav;
mod paint;
mod preview_pane;
mod scene;
mod selection;
mod shortcuts;
mod sidebar;
mod tabstrip;

use windows::core::w;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

fn main() {
    // SAFETY: Initializes COM (STA) once on the UI thread for shell icons and WIC.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let start = start_folder(std::env::args().nth(1));
    let result = luna_ui::host::run(
        w!("LunaExplorerMain"),
        w!("Luna Explorer"),
        (1200.0, 780.0),
        |hwnd, dpi| app::App::new(hwnd, dpi, start),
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
