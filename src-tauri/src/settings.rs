use crate::error::AppError;
use crate::model::{AppSession, AppSettings};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

const SETTINGS_FILE: &str = "settings.json";
const SESSION_FILE: &str = "session.json";

/// Resolves the Luna Explorer user configuration directory (`%APPDATA%\luna`).
pub fn config_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("luna")
}

fn load_json_or_default<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(raw) = fs::read_to_string(path) else {
        return T::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_json_atomic<T: Serialize>(dir: &Path, file_name: &str, value: &T) -> Result<(), AppError> {
    let span = crate::perf_log::PerfSpan::start("config_write");
    fs::create_dir_all(dir).map_err(|e| AppError::Internal(e.to_string()))?;
    let target = dir.join(file_name);
    let tmp = dir.join(format!("{file_name}.tmp"));
    let json =
        serde_json::to_string_pretty(value).map_err(|e| AppError::Internal(e.to_string()))?;
    let bytes = json.len();
    fs::write(&tmp, json).map_err(|e| AppError::Internal(e.to_string()))?;
    fs::rename(&tmp, &target).map_err(|e| AppError::Internal(e.to_string()))?;
    span.finish(&format!("file={file_name} bytes={bytes}"));
    Ok(())
}

/// Loads persisted user settings from `dir`, falling back to defaults when missing or corrupt.
pub fn load_settings_from(dir: &Path) -> AppSettings {
    load_json_or_default(&dir.join(SETTINGS_FILE))
}

/// Atomically persists user settings to `dir/settings.json`.
pub fn save_settings_to(dir: &Path, settings: &AppSettings) -> Result<(), AppError> {
    save_json_atomic(dir, SETTINGS_FILE, settings)
}

/// Loads persisted tab session from `dir`, falling back to empty session when missing or corrupt.
pub fn load_session_from(dir: &Path) -> AppSession {
    load_json_or_default(&dir.join(SESSION_FILE))
}

/// Atomically persists workspace tab session to `dir/session.json`.
pub fn save_session_to(dir: &Path, session: &AppSession) -> Result<(), AppError> {
    save_json_atomic(dir, SESSION_FILE, session)
}

/// Loads user settings from `%APPDATA%\luna\settings.json`.
pub fn load_settings() -> AppSettings {
    load_settings_from(&config_dir())
}

/// Persists user settings to `%APPDATA%\luna\settings.json`.
pub fn save_settings(settings: &AppSettings) -> Result<(), AppError> {
    save_settings_to(&config_dir(), settings)
}

/// Loads tab session from `%APPDATA%\luna\session.json`.
pub fn load_session() -> AppSession {
    load_session_from(&config_dir())
}

/// Persists tab session to `%APPDATA%\luna\session.json`.
pub fn save_session(session: &AppSession) -> Result<(), AppError> {
    save_session_to(&config_dir(), session)
}

#[cfg(test)]
mod tests {
    use super::{load_session_from, load_settings_from, save_session_to, save_settings_to};
    use crate::model::{AppSession, AppSettings, DefaultExplorerPrompt, TabSnapshot, ViewMode};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn settings_returns_defaults_on_missing_or_corrupt_and_roundtrips() {
        let dir = tempdir().expect("temp dir");
        assert_eq!(load_settings_from(dir.path()), AppSettings::default());

        fs::write(dir.path().join("settings.json"), "{invalid json").unwrap();
        assert_eq!(load_settings_from(dir.path()), AppSettings::default());

        // Legacy settings JSON without default-explorer prompt fields falls back cleanly.
        fs::write(
            dir.path().join("settings.json"),
            r#"{"showHidden":false,"viewMode":"grid96"}"#,
        )
        .unwrap();
        let legacy = load_settings_from(dir.path());
        assert_eq!(
            legacy.default_explorer_prompt,
            DefaultExplorerPrompt::Unasked
        );
        assert_eq!(legacy.default_explorer_snooze_until, 0);

        let custom = AppSettings {
            show_hidden: false,
            show_extensions: false,
            view_mode: ViewMode::Grid192,
            preview_open: true,
            default_explorer_prompt: DefaultExplorerPrompt::Snoozed,
            default_explorer_snooze_until: 1_800_000_000_000,
        };
        save_settings_to(dir.path(), &custom).expect("save settings");
        assert_eq!(load_settings_from(dir.path()), custom);
    }

    #[test]
    fn session_returns_empty_on_missing_and_roundtrips() {
        let dir = tempdir().expect("temp dir");
        assert_eq!(load_session_from(dir.path()), AppSession::default());

        let session = AppSession {
            active_index: 1,
            tabs: vec![
                TabSnapshot {
                    path: r"C:\Work".to_owned(),
                    history: vec![r"C:\".to_owned(), r"C:\Work".to_owned()],
                    history_index: 1,
                    sort_key: "size".to_owned(),
                    sort_dir: "desc".to_owned(),
                },
                TabSnapshot {
                    path: r"D:\Data".to_owned(),
                    history: vec![r"D:\Data".to_owned()],
                    history_index: 0,
                    sort_key: "name".to_owned(),
                    sort_dir: "asc".to_owned(),
                },
            ],
        };
        save_session_to(dir.path(), &session).expect("save session");
        assert_eq!(load_session_from(dir.path()), session);
    }
}
