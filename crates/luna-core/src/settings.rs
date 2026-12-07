//! Small persistent settings: `key=value` lines in `%LOCALAPPDATA%\Luna\settings.ini`.
//! Keys may repeat (lists such as pinned folders). Unknown keys are kept untouched.

use std::path::{Path, PathBuf};

use crate::CoreError;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pairs: Vec<(String, String)>,
}

impl Settings {
    /// Parses `key=value` lines; blank lines and `#` comments are skipped.
    pub fn parse(text: &str) -> Self {
        let pairs = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
            .collect();
        Self { pairs }
    }

    pub fn to_text(&self) -> String {
        self.pairs
            .iter()
            .map(|(k, v)| format!("{k}={v}\n"))
            .collect()
    }

    /// First value of `key`.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Every value of a repeated `key`, in order.
    pub fn all(&self, key: &str) -> Vec<String> {
        self.pairs
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .collect()
    }

    /// Replaces every value of `key` with `value`.
    pub fn set(&mut self, key: &str, value: &str) {
        self.set_all(key, &[value.to_owned()]);
    }

    /// Replaces every value of `key` with `values` (keeps the position of the first one).
    pub fn set_all(&mut self, key: &str, values: &[String]) {
        let at = self.pairs.iter().position(|(k, _)| k == key);
        self.pairs.retain(|(k, _)| k != key);
        let at = at.unwrap_or(self.pairs.len()).min(self.pairs.len());
        let new = values.iter().map(|v| (key.to_owned(), v.clone()));
        self.pairs.splice(at..at, new);
    }

    /// Loads from `path`; a missing or unreadable file gives empty settings.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    /// Writes atomically (temp file, then rename) so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        let shown = path.to_string_lossy().into_owned();
        let io = |_| CoreError::InvalidPath(shown.clone());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.to_text()).map_err(io)?;
        std::fs::rename(&tmp, path).map_err(io)
    }
}

/// `%LOCALAPPDATA%\Luna`.
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Luna"))
}

/// `%LOCALAPPDATA%\Luna\settings.ini`.
pub fn default_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join("settings.ini"))
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn parses_sets_and_round_trips() {
        let mut s = Settings::parse("# c\npin=C:\\a\nwidth = 120\n\npin=D:\\b\nbad line\n");
        assert_eq!(s.all("pin"), vec!["C:\\a", "D:\\b"]);
        assert_eq!(s.get("width"), Some("120"));
        s.set("width", "90");
        s.set_all("pin", &["E:\\c".to_owned()]);
        s.set("new", "1");
        assert_eq!(s.to_text(), "pin=E:\\c\nwidth=90\nnew=1\n");
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn saves_and_loads_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("settings.ini");
        assert_eq!(Settings::load(&path), Settings::default());
        let mut s = Settings::default();
        s.set("theme", "dark");
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).get("theme"), Some("dark"));
        assert!(!path.with_extension("tmp").exists());
    }
}
