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
                let (status, mime, content_range, body) =
                    fs::preview::serve_preview_request(&uri, range.as_deref());
                let mut builder = tauri::http::Response::builder()
                    .status(status)
                    .header("Content-Type", mime)
                    .header("Accept-Ranges", "bytes")
                    .header("Cache-Control", "no-store")
                    .header("Access-Control-Allow-Origin", "*");
                if let Some(cr) = content_range {
                    builder = builder.header("Content-Range", cr);
                }
                if let Ok(resp) = builder.body(body) {
                    responder.respond(resp);
                }
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_dir,
            commands::cancel_list,
            commands::dir_size,
            commands::cancel_dir_size,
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
