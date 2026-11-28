//! Luna Explorer (native). Usage: `luna.exe [folder]` — opens the folder, or the user profile.
#![windows_subsystem = "windows"]

mod app;
mod layout;
mod model;
mod nav;
mod paint;
mod scene;

use windows::core::w;

fn main() {
    let start = start_folder(std::env::args().nth(1), std::env::var("USERPROFILE").ok());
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

/// First CLI argument if given, else the user profile, else `C:\`.
fn start_folder(arg: Option<String>, profile: Option<String>) -> String {
    arg.filter(|a| !a.trim().is_empty() && !a.starts_with("--"))
        .or(profile)
        .unwrap_or_else(|| r"C:\".to_owned())
}

#[cfg(test)]
mod tests {
    use super::start_folder;

    #[test]
    fn picks_start_folder() {
        assert_eq!(
            start_folder(Some(r"D:\x".into()), Some("P".into())),
            r"D:\x"
        );
        assert_eq!(start_folder(Some("--flag".into()), Some("P".into())), "P");
        assert_eq!(start_folder(None, None), r"C:\");
    }
}
