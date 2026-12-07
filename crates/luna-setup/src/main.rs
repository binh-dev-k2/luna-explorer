#![windows_subsystem = "windows"]

mod installer;
mod paint;
mod ui;

use std::path::PathBuf;

use installer::{launch_installed, run_install, InstallOpts};
use luna_core::autostart::RUN_KEY;
use luna_core::install::{self, Layout};

fn apply_cli_flags(opts: &mut InstallOpts, args: &[String]) {
    if let Some(dir) = args
        .iter()
        .find_map(|a| a.strip_prefix("--dir="))
        .filter(|s| !s.is_empty())
    {
        opts.dir = PathBuf::from(dir);
    }
    if args.iter().any(|a| a == "--no-desktop") {
        opts.desktop_shortcut = false;
    }
    if args.iter().any(|a| a == "--no-autostart") {
        opts.autostart = false;
    }
    if args.iter().any(|a| a == "--default-fm") {
        opts.default_fm = true;
    }
    if args.iter().any(|a| a == "--no-launch") {
        opts.launch_after = false;
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let silent = args.iter().any(|a| a == "--silent" || a == "--yes");
    let elevated = args.iter().any(|a| a == "--elevated");

    let Some(mut opts) = InstallOpts::default_user() else {
        if !silent {
            ui::show_error("Không đọc được biến môi trường LOCALAPPDATA/APPDATA.");
        }
        std::process::exit(1);
    };
    apply_cli_flags(&mut opts, &args);

    if silent {
        let Ok(setup_exe) = std::env::current_exe() else {
            std::process::exit(1);
        };
        let Some(mut layout) = Layout::user() else {
            std::process::exit(1);
        };
        layout.dir = opts.dir.clone();
        let desk = install::desktop_shortcut();
        match run_install(
            &setup_exe,
            &opts,
            &layout,
            r"Software\Classes",
            RUN_KEY,
            desk.as_deref(),
        ) {
            Ok(exe) => {
                if opts.launch_after && !elevated {
                    launch_installed(&exe);
                }
                std::process::exit(0);
            }
            Err(_) => std::process::exit(1),
        }
    }

    std::process::exit(ui::run_wizard(opts));
}
