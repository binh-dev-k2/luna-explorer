//! Per-user Windows startup entry (`HKCU\...\Run\LunaLauncher`) for `luna-launcher.exe`.

use std::path::{Path, PathBuf};

use crate::{winreg, CoreError};

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const VALUE_NAME: &str = "LunaLauncher";

pub fn command_for(launcher_exe: &Path) -> String {
    format!("\"{}\"", launcher_exe.display())
}

pub fn default_launcher_exe() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|p| p.with_file_name("luna-launcher.exe"))
}

pub fn is_enabled(run_key: &str, launcher_exe: &Path) -> bool {
    let want = command_for(launcher_exe);
    winreg::get_str(run_key, Some(VALUE_NAME)).is_some_and(|v| v.trim().eq_ignore_ascii_case(&want))
}

pub fn set_enabled(run_key: &str, launcher_exe: &Path, on: bool) -> Result<(), CoreError> {
    if on {
        winreg::set_str(run_key, Some(VALUE_NAME), &command_for(launcher_exe))
    } else {
        winreg::delete_value(run_key, Some(VALUE_NAME))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enables_and_disables_under_test_key() {
        let key = r"Software\LunaTest\autostart";
        winreg::delete_tree(key).unwrap();
        let exe = PathBuf::from(r"C:\Users\Test\AppData\Local\Luna\luna-launcher.exe");
        assert!(!is_enabled(key, &exe));
        set_enabled(key, &exe, true).unwrap();
        assert!(is_enabled(key, &exe));
        set_enabled(key, &exe, false).unwrap();
        assert!(!is_enabled(key, &exe));
        winreg::delete_tree(key).unwrap();
    }
}
