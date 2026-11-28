#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use luna_explorer_lib::shell::default_explorer::{cleanup_default_explorer, set_default_explorer};
use luna_explorer_lib::shell::launch_args::{
    classify_launch_args, forward_to_explorer, LaunchAction,
};

fn main() {
    luna_explorer_lib::perf_log::init();
    let exit_code = match classify_launch_args(std::env::args()) {
        LaunchAction::CleanupDefaultExplorer => {
            if let Err(err) = cleanup_default_explorer() {
                eprintln!("{err}");
                1
            } else {
                0
            }
        }
        LaunchAction::EnableDefaultExplorer => {
            if let Err(err) = set_default_explorer(true) {
                eprintln!("{err}");
                1
            } else {
                0
            }
        }
        LaunchAction::ForwardToExplorer(target) => {
            if let Err(err) = forward_to_explorer(&target) {
                eprintln!("{err}");
                1
            } else {
                0
            }
        }
        LaunchAction::OpenDir(_) | LaunchAction::OpenHome | LaunchAction::None => {
            if let Err(err) = luna_explorer_lib::run() {
                eprintln!("{err}");
                1
            } else {
                0
            }
        }
    };
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}
