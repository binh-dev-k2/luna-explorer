//! `luna.exe --install` and `luna.exe --uninstall` (the latter is what Windows Settings > Apps
//! runs). Both confirm with a message box and never need admin rights.

use luna_core::install::{self, Layout, INSTALL_ARG, UNINSTALL_ARG};
use windows::core::{w, PCWSTR};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO,
    MESSAGEBOX_STYLE,
};

fn message(text: &str, style: MESSAGEBOX_STYLE) -> bool {
    let wide = luna_core::path::to_wide_z(text);
    // SAFETY: Modal message box with NUL-terminated strings and no owner.
    unsafe { MessageBoxW(None, PCWSTR(wide.as_ptr()), w!("Luna Explorer"), style) == IDYES }
}

/// Handles setup switches; `Some(exit code)` when the process should end afterwards.
pub fn run(arg: Option<&str>) -> Option<i32> {
    let layout = Layout::user()?;
    match arg? {
        a if a == INSTALL_ARG => Some(do_install(&layout)),
        a if a == UNINSTALL_ARG => Some(do_uninstall(&layout)),
        _ => None,
    }
}

fn do_install(layout: &Layout) -> i32 {
    let Ok(src) = std::env::current_exe() else {
        return 1;
    };
    match install::install(&src, layout, env!("CARGO_PKG_VERSION")) {
        Ok(exe) => {
            // Open the installed copy right away; failing that, the Start menu has it.
            let _ = std::process::Command::new(exe).spawn();
            0
        }
        Err(e) => {
            message(&format!("Luna couldn't be installed:\n{e}"), MB_ICONERROR);
            1
        }
    }
}

fn do_uninstall(layout: &Layout) -> i32 {
    let ask =
        "Remove Luna Explorer from this PC?\n\nYour settings in %LOCALAPPDATA%\\Luna are kept.";
    if !message(ask, MB_YESNO | MB_ICONQUESTION) {
        return 0;
    }
    match install::uninstall(layout, r"Software\Classes") {
        Ok(()) => {
            message("Luna Explorer was removed.", MB_ICONINFORMATION);
            0
        }
        Err(e) => {
            message(
                &format!("Luna couldn't be removed completely:\n{e}"),
                MB_ICONERROR,
            );
            1
        }
    }
}
