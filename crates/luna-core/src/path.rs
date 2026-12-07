//! Windows path normalization (ported from the Tauri backend) and navigation helpers.

use crate::CoreError;

/// Converts a path (drive, relative, UNC or `\\?\`) into normalized extended-length form.
pub fn normalize_extended(raw: &str) -> Result<String, CoreError> {
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(CoreError::InvalidPath(raw.to_owned()));
    }
    let normalized = raw.replace('/', "\\");
    if let Some(unc) = normalized.strip_prefix(r"\\?\UNC\") {
        return Ok(format!(r"\\?\UNC\{}", collapse_unc(unc, raw)?));
    }
    if let Some(body) = normalized.strip_prefix(r"\\?\") {
        return drive_extended(body, raw);
    }
    if let Some(unc) = normalized.strip_prefix(r"\\") {
        return Ok(format!(r"\\?\UNC\{}", collapse_unc(unc, raw)?));
    }
    if is_drive_prefixed(&normalized) {
        return drive_extended(&normalized, raw);
    }
    let cwd = std::env::current_dir().map_err(|_| CoreError::InvalidPath(raw.to_owned()))?;
    drive_extended(&cwd.join(&normalized).to_string_lossy(), raw)
}

/// Strips the `\\?\` / `\\?\UNC\` prefix for display.
pub fn display(extended: &str) -> String {
    if let Some(unc) = extended.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    extended
        .strip_prefix(r"\\?\")
        .unwrap_or(extended)
        .to_owned()
}

/// Parent folder of a display path, or `None` at a drive/share root.
pub fn parent(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('\\');
    if is_drive_prefixed(trimmed) && trimmed.len() <= 2 {
        return None;
    }
    let idx = trimmed.rfind('\\')?;
    let head = &trimmed[..idx];
    if head.is_empty() || head == r"\" {
        return None;
    }
    if is_drive_prefixed(head) && head.len() == 2 {
        return Some(format!("{head}\\"));
    }
    if head.starts_with(r"\\") && head.trim_start_matches('\\').split('\\').count() < 2 {
        let unc_root = head.trim_matches('\\');
        if unc_root.eq_ignore_ascii_case("wsl$") || unc_root.eq_ignore_ascii_case("wsl.localhost") {
            return Some(head.to_owned());
        }
        return None;
    }
    Some(head.to_owned())
}

/// Joins a child name onto a display path.
pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('\\') {
        format!("{dir}{name}")
    } else {
        format!("{dir}\\{name}")
    }
}

/// Breadcrumb segments as `(label, full path)` pairs.
pub fn segments(path: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cur: Option<String> = Some(path.to_owned());
    while let Some(p) = cur {
        let next = parent(&p);
        let label = if next.is_none() && p.starts_with(r"\\") {
            p.trim_end_matches('\\').to_owned()
        } else {
            let tail = p
                .trim_end_matches('\\')
                .rsplit('\\')
                .next()
                .unwrap_or(&p)
                .to_owned();
            if tail.is_empty() {
                p.clone()
            } else {
                tail
            }
        };
        out.push((label, p));
        cur = next;
    }
    out.reverse();
    out
}

/// NUL-terminated UTF-16 for Win32 calls.
pub fn to_wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn is_drive_prefixed(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn drive_extended(body: &str, raw: &str) -> Result<String, CoreError> {
    if !is_drive_prefixed(body) {
        return Err(CoreError::InvalidPath(raw.to_owned()));
    }
    let drive = body.as_bytes()[0].to_ascii_uppercase() as char;
    let rest = body.get(2..).unwrap_or("");
    let rest = if rest.is_empty() { "\\" } else { rest };
    if !rest.starts_with('\\') {
        return Err(CoreError::InvalidPath(raw.to_owned()));
    }
    let collapsed = collapse(rest);
    Ok(if collapsed.is_empty() {
        format!(r"\\?\{drive}:\")
    } else {
        format!(r"\\?\{drive}:\{collapsed}")
    })
}

fn collapse_unc(body: &str, raw: &str) -> Result<String, CoreError> {
    let parts: Vec<&str> = body.split('\\').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 {
        return Err(CoreError::InvalidPath(raw.to_owned()));
    }
    let tail = collapse(&parts[2..].join("\\"));
    let root = format!("{}\\{}", parts[0], parts[1]);
    Ok(if tail.is_empty() {
        root
    } else {
        format!("{root}\\{tail}")
    })
}

fn collapse(part: &str) -> String {
    let mut stack: Vec<&str> = Vec::new();
    for seg in part.split('\\') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            s => stack.push(s),
        }
    }
    stack.join("\\")
}

#[cfg(test)]
mod tests {
    use super::{display, join, normalize_extended, parent, segments};

    #[test]
    fn normalizes_drive_unc_and_dots() {
        assert_eq!(
            normalize_extended("c:/Users/./a/../b").unwrap(),
            r"\\?\C:\Users\b"
        );
        assert_eq!(normalize_extended("D:").unwrap(), r"\\?\D:\");
        assert_eq!(
            normalize_extended(r"\\srv\share\x").unwrap(),
            r"\\?\UNC\srv\share\x"
        );
        assert!(normalize_extended("").is_err());
        assert!(normalize_extended(r"\\srv").is_err());
    }

    #[test]
    fn display_and_navigation() {
        assert_eq!(display(r"\\?\C:\Users"), r"C:\Users");
        assert_eq!(display(r"\\?\UNC\srv\share"), r"\\srv\share");
        assert_eq!(parent(r"C:\Users\binh"), Some(r"C:\Users".into()));
        assert_eq!(parent(r"C:\Users"), Some(r"C:\".into()));
        assert_eq!(parent(r"C:\"), None);
        assert_eq!(parent(r"\\srv\share"), None);
        assert_eq!(parent(r"\\wsl$\Ubuntu"), Some(r"\\wsl$".into()));
        assert_eq!(parent(r"\\wsl$"), None);
        assert_eq!(join(r"C:\", "a"), r"C:\a");
        assert_eq!(join(r"C:\a", "b"), r"C:\a\b");
    }

    #[test]
    fn breadcrumb_segments() {
        let s = segments(r"C:\Users\binh");
        let labels: Vec<&str> = s.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, vec![r"C:", "Users", "binh"]);
        assert_eq!(s[0].1, r"C:\");
        assert_eq!(
            segments(r"\\srv\share\sub"),
            vec![
                (r"\\srv\share".to_owned(), r"\\srv\share".to_owned()),
                ("sub".to_owned(), r"\\srv\share\sub".to_owned()),
            ]
        );
    }
}
