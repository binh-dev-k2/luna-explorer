//! `luna.exe --install` and `luna.exe --uninstall` (the latter is what Windows Settings > Apps
//! runs). Both confirm with a message box and never need admin rights.

use luna_core::install::{self, Layout, INSTALL_ARG, UNINSTALL_ARG};
use windows::core::{w, PCWSTR};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO,
    MESSAGEBOX_STYLE,
};

const PURGE_ARG: &str = "--purge";
const YES_ARG: &str = "--yes";
#[cfg(debug_assertions)]
const REG_PREFIX_ARG: &str = "--reg-prefix=";

fn message(text: &str, style: MESSAGEBOX_STYLE) -> bool {
    let wide = luna_core::path::to_wide_z(text);
    // SAFETY: Modal message box with NUL-terminated strings and no owner.
    unsafe { MessageBoxW(None, PCWSTR(wide.as_ptr()), w!("Luna Explorer"), style) == IDYES }
}

fn reg_keys(args: &[String], layout: &mut Layout) -> (String, String) {
    #[cfg(debug_assertions)]
    if let Some(prefix) = args
        .iter()
        .find_map(|a| a.strip_prefix(REG_PREFIX_ARG))
        .filter(|p| !p.is_empty())
    {
        layout.uninstall_key = format!(r"{prefix}\Uninstall");
        return (format!(r"{prefix}\Classes"), format!(r"{prefix}\Run"));
    }
    let _ = (args, layout);
    (
        r"Software\Classes".to_owned(),
        luna_core::autostart::RUN_KEY.to_owned(),
    )
}

/// Handles setup switches; `Some(exit code)` when the process should end afterwards.
pub fn run(args: &[String]) -> Option<i32> {
    let cmd = args.first().map(String::as_str)?;
    if cmd != INSTALL_ARG && cmd != UNINSTALL_ARG {
        return None;
    }
    let mut layout = Layout::user()?;
    let (classes, run_key) = reg_keys(args, &mut layout);
    let quiet = args.iter().any(|a| a == YES_ARG);
    let purge = args.iter().any(|a| a == PURGE_ARG);
    if cmd == INSTALL_ARG {
        Some(do_install(&layout, quiet))
    } else {
        Some(do_uninstall(&layout, &classes, &run_key, quiet, purge))
    }
}

fn do_install(layout: &Layout, quiet: bool) -> i32 {
    let Ok(src) = std::env::current_exe() else {
        return 1;
    };
    match install::install(&src, layout, env!("CARGO_PKG_VERSION")) {
        Ok(exe) => {
            if !quiet {
                // Open the installed copy right away; failing that, the Start menu has it.
                let _ = std::process::Command::new(exe).spawn();
            }
            0
        }
        Err(e) => {
            if !quiet {
                message(&format!("Luna couldn't be installed:\n{e}"), MB_ICONERROR);
            }
            1
        }
    }
}

fn do_uninstall(
    layout: &Layout,
    classes: &str,
    run_key: &str,
    quiet: bool,
    purge_flag: bool,
) -> i32 {
    if !quiet {
        let ask = "Remove Luna Explorer from this PC?\n\nYour settings in %LOCALAPPDATA%\\Luna are kept by default.";
        if !message(ask, MB_YESNO | MB_ICONQUESTION) {
            return 0;
        }
    }
    let data = install::data_dir();
    let purge = if quiet {
        purge_flag
    } else if purge_flag {
        true
    } else if data.as_ref().is_some_and(|d| d.exists()) {
        message(
            "Also delete your personal settings in %LOCALAPPDATA%\\Luna (settings.ini)?\n\nChoose No to keep them.",
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        )
    } else {
        false
    };
    let purge_ref = purge.then_some(data.as_deref()).flatten();
    match install::uninstall_with(layout, classes, run_key, purge_ref) {
        Ok(()) => {
            if !quiet {
                message("Luna Explorer was removed.", MB_ICONINFORMATION);
            }
            0
        }
        Err(e) => {
            if !quiet {
                message(
                    &format!("Luna couldn't be removed completely:\n{e}"),
                    MB_ICONERROR,
                );
            }
            1
        }
    }
}
