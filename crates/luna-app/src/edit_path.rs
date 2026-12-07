//! Typed paths: resolving what was typed into the address bar, and Tab completion.

use super::*;

/// Where a typed address leads.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Typed {
    Folder(String),
    File {
        dir: String,
        name: String,
    },
    /// `shell:…` locations and URLs, handed to the shell.
    Shell(String),
    Home,
    NotFound(String),
    Empty,
}

/// Expands `%NAME%` environment variables; unknown names stay as typed.
fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        let after = &rest[a + 1..];
        let Some(b) = after.find('%') else { break };
        let name = &after[..b];
        out.push_str(&rest[..a]);
        match std::env::var(name).ok().filter(|_| !name.is_empty()) {
            Some(v) => out.push_str(&v),
            None => out.push_str(&rest[a..a + b + 2]),
        }
        rest = &after[b + 1..];
    }
    out.push_str(rest);
    out
}

/// Cleans up a folder path the way the views store it (`C:` → `C:\`, no trailing `\`).
fn tidy(p: &str) -> String {
    let t = p.trim_end_matches(['\\', '/']);
    if t.len() == 2 && t.ends_with(':') {
        format!("{t}\\")
    } else if t.is_empty() {
        p.to_owned()
    } else {
        t.replace('/', "\\")
    }
}

/// Resolves typed text against the current folder `cur` (relative paths and `..` allowed).
pub(super) fn resolve_typed(text: &str, cur: &str) -> Typed {
    let t = text.trim().trim_matches('"').trim();
    if t.is_empty() {
        return Typed::Empty;
    }
    if t.eq_ignore_ascii_case("home") {
        return Typed::Home;
    }
    if t.eq_ignore_ascii_case("recycle bin")
        || t.eq_ignore_ascii_case("thùng rác")
        || t.eq_ignore_ascii_case(crate::recycle::RECYCLE_BIN)
    {
        return Typed::Folder(crate::recycle::RECYCLE_BIN.to_owned());
    }
    if t.to_ascii_lowercase().starts_with("shell:") || t.contains("://") {
        return Typed::Shell(t.to_owned());
    }
    let expanded = expand_env(t);
    if expanded.starts_with("\\\\") || expanded.starts_with("//") {
        return match luna_core::path::normalize_extended(&expanded) {
            Ok(ext) => Typed::Folder(luna_core::path::display(&ext)),
            Err(_) => Typed::NotFound(t.to_owned()),
        };
    }
    let p = std::path::Path::new(&expanded);
    let no_base = cur == HOME || cur == crate::recycle::RECYCLE_BIN;
    let joined = if p.is_absolute() || no_base {
        p.to_path_buf()
    } else {
        std::path::Path::new(cur).join(p)
    };
    let full = std::path::absolute(&joined).unwrap_or(joined);
    let shown = full.to_string_lossy().into_owned();
    if luna_core::zip_vfs::split_zip_path(&shown).is_some() {
        return Typed::Folder(tidy(&shown));
    }
    if full.is_dir() {
        return Typed::Folder(tidy(&shown));
    }
    if full.is_file() {
        let name = full
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir = full
            .parent()
            .map(|d| tidy(&d.to_string_lossy()))
            .unwrap_or_default();
        return Typed::File { dir, name };
    }
    Typed::NotFound(t.to_owned())
}

/// Most suggestions shown under the address bar.
pub(super) const SUGGEST_MAX: usize = 8;

/// Suggestions for typed `text`: remembered paths that start with it, then matching
/// subfolders. Network paths only use history (listing a share could stall the UI).
pub(super) fn suggestions(text: &str, history: &[String]) -> Vec<String> {
    let t = text.trim().trim_matches('"');
    let lower = t.to_lowercase();
    let mut out: Vec<String> = history
        .iter()
        .filter(|h| h.to_lowercase().starts_with(&lower) && !h.eq_ignore_ascii_case(t))
        .cloned()
        .collect();
    let expanded = expand_env(t);
    if let Some(cut) = expanded
        .rfind(['\\', '/'])
        .filter(|_| !expanded.starts_with("\\\\"))
    {
        let (dir, prefix) = (&expanded[..=cut], &expanded[cut + 1..]);
        for name in subfolders_starting(dir, prefix) {
            let full = format!("{dir}{name}");
            if !out.iter().any(|o| o.eq_ignore_ascii_case(&full)) {
                out.push(full);
            }
        }
    }
    out.truncate(SUGGEST_MAX);
    out
}

/// Subfolders of `dir` whose names start with `prefix` (case-insensitive), sorted.
fn subfolders_starting(dir: &str, prefix: &str) -> Vec<String> {
    let lower = prefix.to_lowercase();
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.to_lowercase().starts_with(&lower))
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|n| n.to_lowercase());
    out
}

/// `true` for Explorer `shell:…` namespaces (unlike web URLs with `://`).
fn is_shell_folder(target: &str) -> bool {
    target.len() >= 6 && target[..6].eq_ignore_ascii_case("shell:")
}

impl App {
    /// Enter in the address bar: open the folder, reveal the file, or report what failed.
    pub(in crate::app) fn go_to_typed(&mut self, text: &str) {
        match resolve_typed(text, &self.model.path) {
            Typed::Empty => {}
            Typed::Home => self.navigate(HOME.to_owned(), true),
            Typed::Folder(p) => {
                self.remember_typed(&p);
                self.navigate(p, true);
            }
            Typed::File { dir, name } => {
                self.remember_typed(&dir);
                self.navigate(dir, true);
                self.restore = Some(Restore {
                    offset: 0.0,
                    names: vec![name.clone()],
                    focus: Some(name),
                    reveal: true,
                });
            }
            Typed::Shell(target) if target.eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL) => {
                self.navigate(target, true);
            }
            Typed::Shell(target) if target.eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL) => {
                self.navigate(target, true);
            }
            Typed::Shell(target) if is_shell_folder(&target) => {
                self.open_shell_folder(
                    &target,
                    target.eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL),
                );
            }
            Typed::Shell(target) => {
                let wide = path::to_wide_z(&target);
                // SAFETY: `wide` is NUL-terminated; the shell resolves the URL.
                unsafe {
                    ShellExecuteW(
                        Some(self.hwnd),
                        w!("open"),
                        PCWSTR(wide.as_ptr()),
                        None,
                        None,
                        SW_SHOWNORMAL,
                    )
                };
            }
            Typed::NotFound(t) => {
                self.flash = Some(crate::i18n::cant_find(&t));
                self.dirty_status = true;
            }
        }
    }

    /// Tab / Shift+Tab: complete the last segment with the next/previous matching subfolder.
    pub(super) fn complete_address(&mut self, back: bool) -> Result<()> {
        let Some((Target::Address, field)) = &self.edit.active else {
            return Ok(());
        };
        if self.edit.complete.is_none() {
            let text = expand_env(field.text());
            let Some(cut) = text.rfind(['\\', '/']) else {
                return Ok(());
            };
            let (dir, prefix) = (text[..=cut].to_owned(), &text[cut + 1..]);
            let matches = subfolders_starting(&dir, prefix);
            if matches.is_empty() {
                return Ok(());
            }
            self.edit.complete = Some(Completion {
                dir,
                matches,
                current: None,
            });
        }
        let Some(c) = self.edit.complete.as_mut() else {
            return Ok(());
        };
        let n = c.matches.len();
        let pick = match (c.current, back) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        c.current = Some(pick);
        let completed = format!("{}{}", c.dir, c.matches[pick]);
        if let Some((_, field)) = self.edit.active.as_mut() {
            field.set_text(&completed);
        }
        self.edit_changed()
    }
}

#[cfg(test)]
mod tests {
    use super::{expand_env, is_shell_folder, resolve_typed, subfolders_starting, tidy, Typed};
    use crate::home::HOME;

    #[test]
    fn resolves_folders_files_relative_and_special() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_string_lossy().into_owned();
        std::fs::create_dir(dir.path().join("Sub")).unwrap();
        std::fs::write(dir.path().join("Sub").join("a.txt"), b"x").unwrap();
        let sub = format!("{root}\\Sub");
        assert_eq!(
            resolve_typed(&format!("\"{sub}\\\" "), HOME),
            Typed::Folder(sub.clone())
        );
        assert_eq!(resolve_typed("Sub", &root), Typed::Folder(sub.clone()));
        assert_eq!(resolve_typed("..", &sub), Typed::Folder(tidy(&root)));
        assert_eq!(
            resolve_typed("a.txt", &sub),
            Typed::File {
                dir: sub.clone(),
                name: "a.txt".into()
            }
        );
        assert_eq!(resolve_typed("nope", &root), Typed::NotFound("nope".into()));
        assert_eq!(
            resolve_typed("shell:Downloads", &root),
            Typed::Shell("shell:Downloads".into())
        );
        assert!(is_shell_folder("shell:NetworkPlacesFolder"));
        assert!(is_shell_folder("SHELL:Downloads"));
        assert!(!is_shell_folder("https://example.com"));
        assert_eq!(resolve_typed("  ", &root), Typed::Empty);
        assert_eq!(resolve_typed("Home", &root), Typed::Home);
        assert_eq!(
            resolve_typed("Recycle Bin", &root),
            Typed::Folder(crate::recycle::RECYCLE_BIN.into())
        );
        assert_eq!(
            resolve_typed(r"\\server\share", HOME),
            Typed::Folder(r"\\server\share".into())
        );
        assert_eq!(
            resolve_typed(r"\\server\share\sub\", HOME),
            Typed::Folder(r"\\server\share\sub".into())
        );
        assert_eq!(
            resolve_typed(r"\\server", HOME),
            Typed::NotFound(r"\\server".into())
        );
    }

    #[test]
    fn expands_env_and_tidies() {
        std::env::set_var("LUNA_TEST_VAR", r"C:\x");
        assert_eq!(expand_env(r"%LUNA_TEST_VAR%\y"), r"C:\x\y");
        assert_eq!(expand_env("%NOPE_LUNA% 100%"), "%NOPE_LUNA% 100%");
        assert_eq!(tidy("C:"), r"C:\");
        assert_eq!(tidy(r"D:\a\b\"), r"D:\a\b");
        assert_eq!(tidy("D:/a/b"), r"D:\a\b");
    }

    #[test]
    fn suggests_history_then_subfolders() {
        let dir = tempfile::tempdir().unwrap();
        for d in ["Music", "movies"] {
            std::fs::create_dir(dir.path().join(d)).unwrap();
        }
        let root = dir.path().to_string_lossy().into_owned();
        let hist = vec![format!("{root}\\Mail"), r"C:\Other".to_owned()];
        let got = super::suggestions(&format!("{root}\\m"), &hist);
        assert_eq!(
            got,
            vec![
                format!("{root}\\Mail"),
                format!("{root}\\movies"),
                format!("{root}\\Music")
            ]
        );
        assert_eq!(
            super::suggestions("", &hist),
            hist,
            "empty text lists history"
        );
        assert!(
            super::suggestions(r"\\server\sh", &[]).is_empty(),
            "no share listing"
        );
    }

    #[test]
    fn completion_lists_matching_subfolders() {
        let dir = tempfile::tempdir().unwrap();
        for d in ["Music", "movies", "Docs"] {
            std::fs::create_dir(dir.path().join(d)).unwrap();
        }
        std::fs::write(dir.path().join("mfile.txt"), b"x").unwrap();
        let root = dir.path().to_string_lossy().into_owned();
        assert_eq!(subfolders_starting(&root, "m"), vec!["movies", "Music"]);
        assert!(subfolders_starting(&root, "zz").is_empty());
    }
}
