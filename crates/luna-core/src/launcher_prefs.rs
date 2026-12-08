//! Pinned and hidden Launcher entries persisted in `%LOCALAPPDATA%\Luna\launcher_prefs.tsv`.

use std::path::{Path, PathBuf};

use crate::settings::data_dir;
use crate::CoreError;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LauncherPrefs {
    pub pinned: Vec<String>,
    pub hidden: Vec<String>,
}

impl LauncherPrefs {
    pub fn default_path() -> Option<PathBuf> {
        data_dir().map(|d| d.join("launcher_prefs.tsv"))
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(p) = line.strip_prefix("pin\t") {
                push_unique(&mut out.pinned, p);
            } else if let Some(h) = line.strip_prefix("hide\t") {
                push_unique(&mut out.hidden, h);
            }
        }
        out
    }

    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for p in &self.pinned {
            s.push_str(&format!("pin\t{p}\n"));
        }
        for h in &self.hidden {
            s.push_str(&format!("hide\t{h}\n"));
        }
        s
    }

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

    pub fn is_pinned(&self, path: &str) -> bool {
        self.pinned.iter().any(|p| p.eq_ignore_ascii_case(path))
    }

    pub fn is_hidden(&self, path: &str) -> bool {
        self.hidden.iter().any(|h| h.eq_ignore_ascii_case(path))
    }

    pub fn toggle_pin(&mut self, path: &str) -> bool {
        if self.is_pinned(path) {
            self.pinned.retain(|p| !p.eq_ignore_ascii_case(path));
            false
        } else {
            self.hidden.retain(|h| !h.eq_ignore_ascii_case(path));
            push_unique(&mut self.pinned, path);
            true
        }
    }

    pub fn hide(&mut self, path: &str) {
        self.pinned.retain(|p| !p.eq_ignore_ascii_case(path));
        push_unique(&mut self.hidden, path);
    }

    pub fn unhide(&mut self, path: &str) {
        self.hidden.retain(|h| !h.eq_ignore_ascii_case(path));
    }

    pub fn clear_hidden(&mut self) {
        self.hidden.clear();
    }
}

fn push_unique(list: &mut Vec<String>, item: &str) {
    let clean = item.replace(['\t', '\r', '\n'], " ").trim().to_owned();
    if !clean.is_empty() && !list.iter().any(|x| x.eq_ignore_ascii_case(&clean)) {
        list.push(clean);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_hides_and_persists_launcher_prefs() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("launcher_prefs.tsv");
        let mut lp = LauncherPrefs::default();
        assert!(lp.toggle_pin(r"C:\Tools\Code.lnk"));
        assert!(lp.is_pinned(r"c:\tools\code.lnk"));
        lp.hide(r"C:\Uninstall.lnk");
        assert!(lp.is_hidden(r"C:\Uninstall.lnk"));
        lp.save(&p).unwrap();

        let mut loaded = LauncherPrefs::load(&p);
        assert_eq!(loaded, lp);
        loaded.unhide(r"C:\Uninstall.lnk");
        assert!(!loaded.is_hidden(r"C:\Uninstall.lnk"));
    }
}
