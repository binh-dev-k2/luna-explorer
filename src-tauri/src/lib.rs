pub mod commands;
mod commands_tokens;
pub mod error;
pub mod fs;
pub mod model;
pub mod perf_log;
pub mod search;
pub mod settings;
pub mod shell;

use commands::AppState;
use error::AppError;
use shell::launch_args::{
    classify_launch_args, forward_to_explorer, LaunchAction, HOME_TAB_TARGET,
};
use tauri::{Emitter, Manager};

fn focus_and_open_tab(app: &tauri::AppHandle, target: &str) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
    let _ = app.emit("open-folder-tab", target);
}

/// Configures and runs the Tauri v2 application.
pub fn run() -> Result<(), AppError> {
    perf_log::init();
    tauri::Builder::default()
        .setup(|app| {
            let sync_handle = app.handle().clone();
            std::thread::spawn(move || {
                if let Ok(true) = shell::default_explorer::sync_default_explorer_exe_path() {
                    let _ = sync_handle.emit("default-explorer-changed", ());
                }
            });
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(1800)).await;
                if let Some(win) = handle.get_webview_window("main") {
                    if !win.is_visible().unwrap_or(true) {
                        let _ = win.show();
                    }
                }
            });
            Ok(())
        })
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            match classify_launch_args(&argv) {
                LaunchAction::ForwardToExplorer(target) => {
                    let _ = forward_to_explorer(&target);
                    return;
                }
                LaunchAction::OpenDir(dir) => {
                    focus_and_open_tab(app, &dir);
                    return;
                }
                LaunchAction::OpenHome => {
                    focus_and_open_tab(app, HOME_TAB_TARGET);
                    return;
                }
                LaunchAction::CleanupDefaultExplorer | LaunchAction::EnableDefaultExplorer => {
                    return;
                }
                LaunchAction::None => {}
            }
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
            }
        }))
        .manage(AppState::default())
        .register_asynchronous_uri_scheme_protocol("luna-preview", |_ctx, req, responder| {
            let uri = req.uri().to_string();
            let range = req
                .headers()
                .get("range")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            tauri::async_runtime::spawn_blocking(move || {
                let resp = match fs::preview::build_preview_response(&uri, range.as_deref()) {
                    Ok(resp) => resp,
                    Err(_) => fs::preview::build_error_response(500, "Internal preview error"),
                };
                responder.respond(resp);
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_dir,
            commands::cancel_list,
            commands::dir_size,
            commands::cancel_dir_size,
            commands::search,
            commands::list_drives,
            commands::list_quick_access,
            commands::get_icons,
            commands::get_thumbnail,
            commands::read_preview,
            commands::get_settings,
            commands::set_settings,
            commands::get_session,
            commands::set_session,
            commands::get_default_explorer_status,
            commands::set_default_explorer,
            commands::take_initial_open_path,
            commands::show_main_window,
            commands::open_path,
            commands::file_op,
            commands::cancel_file_op,
            commands::clipboard_copy,
            commands::clipboard_paste,
            commands::watch_dir,
            commands::unwatch_dir,
            commands::copy_text,
            commands::open_terminal,
            commands::open_properties,
            commands::query_shell_menu,
            commands::invoke_shell_menu_item,
            commands::close_shell_menu,
            commands::show_context_menu
        ])
        .run(tauri::generate_context!())
        .map_err(|e| AppError::Internal(e.to_string()))
}
