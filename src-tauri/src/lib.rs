pub mod commands;
pub mod error;
pub mod fs;
pub mod model;
pub mod search;
pub mod settings;
pub mod shell;

use commands::AppState;
use error::AppError;

/// Configures and runs the Tauri v2 application.
pub fn run() -> Result<(), AppError> {
    tauri::Builder::default()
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
            commands::open_path,
            commands::file_op,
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
