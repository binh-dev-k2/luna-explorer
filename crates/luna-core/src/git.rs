//! Read-only Git status reader (`git status --porcelain=v2 -z --branch --ignored=matching`),
//! per-folder badge rollups, and timeout guard for huge repositories.

use std::collections::HashMap;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GitBadge {
    Ignored,
    Untracked,
    Added,
    Modified,
    Deleted,
    Conflict,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoStatus {
    pub branch: String,
    pub ahead: u32,
    pub behind: u32,
    /// Forward-slash relative path -> badge.
    pub files: HashMap<String, GitBadge>,
    /// Number of non-ignored changed/untracked/conflicted files.
    pub changed_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitRunOutcome {
    Ok(RepoStatus),
    TimedOut,
    NotGitOrUnavailable,
    Failed(String),
}

/// Walks parents of `dir` to locate the enclosing `.git` directory or worktree root.
pub fn find_repo_root(dir: &Path) -> Option<PathBuf> {
    let mut cur = dir;
    loop {
        let dot_git = cur.join(".git");
        if dot_git.is_dir() || dot_git.is_file() {
            return Some(cur.to_path_buf());
        }
        cur = cur.parent()?;
    }
}

/// Runs read-only `git status` with `-c core.fsmonitor=false`, bounded by `timeout` and `cancel`.
pub fn query_repo_status(
    repo_root: &Path,
    timeout: Duration,
    cancel: &AtomicBool,
) -> GitRunOutcome {
    if cancel.load(Ordering::Relaxed) {
        return GitRunOutcome::Failed("cancelled".into());
    }
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(repo_root)
        .args(["-c", "core.fsmonitor=false", "-c", "safe.directory=*"])
        .args([
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--ignored=matching",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    let Ok(mut child) = cmd.spawn() else {
        return GitRunOutcome::NotGitOrUnavailable;
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        return GitRunOutcome::NotGitOrUnavailable;
    };
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return GitRunOutcome::Failed("cancelled".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = reader.join().unwrap_or_default();
                if !status.success() {
                    return GitRunOutcome::NotGitOrUnavailable;
                }
                return GitRunOutcome::Ok(parse_status_v2_z(&bytes));
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return GitRunOutcome::TimedOut;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(e) => {
                let _ = child.kill();
                return GitRunOutcome::Failed(e.to_string());
            }
        }
    }
}

/// Pure parser for `git status --porcelain=v2 -z --branch --ignored=matching`.
pub fn parse_status_v2_z(raw: &[u8]) -> RepoStatus {
    let mut out = RepoStatus::default();
    let mut parts = raw.split(|&b| b == 0).peekable();
    while let Some(rec) = parts.next() {
        if rec.is_empty() {
            continue;
        }
        let line = String::from_utf8_lossy(rec);
        if let Some(rest) = line.strip_prefix("# branch.head ") {
            out.branch = rest.trim().to_owned();
        } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
            for tok in rest.split_whitespace() {
                if let Some(a) = tok.strip_prefix('+') {
                    out.ahead = a.parse().unwrap_or(0);
                } else if let Some(b) = tok.strip_prefix('-') {
                    out.behind = b.parse().unwrap_or(0);
                }
            }
        } else if let Some(rest) = line.strip_prefix("? ") {
            record_file(&mut out, rest, GitBadge::Untracked);
        } else if let Some(rest) = line.strip_prefix("! ") {
            record_file(&mut out, rest.trim_end_matches('/'), GitBadge::Ignored);
        } else if line.starts_with("1 ") {
            if let Some((xy, path)) = parse_tracked_record(&line, 8) {
                record_file(&mut out, path, classify_xy(xy));
            }
        } else if line.starts_with("2 ") {
            if let Some((xy, path)) = parse_tracked_record(&line, 9) {
                record_file(&mut out, path, classify_xy(xy));
            }
            // Type 2 emits original path as next NUL-delimited token.
            let _ = parts.next();
        } else if line.starts_with("u ") {
            if let Some((_, path)) = parse_tracked_record(&line, 10) {
                record_file(&mut out, path, GitBadge::Conflict);
            }
        }
    }
    out
}

fn parse_tracked_record(line: &str, path_field_idx: usize) -> Option<(&str, &str)> {
    let mut splits = line.splitn(path_field_idx + 1, ' ');
    let _kind = splits.next()?;
    let xy = splits.next()?;
    for _ in 2..path_field_idx {
        splits.next()?;
    }
    let path = splits.next()?;
    Some((xy, path))
}

fn classify_xy(xy: &str) -> GitBadge {
    let b = xy.as_bytes();
    let x = b.first().copied().unwrap_or(b'.');
    let y = b.get(1).copied().unwrap_or(b'.');
    if x == b'U' || y == b'U' || (x == b'A' && y == b'A') || (x == b'D' && y == b'D') {
        GitBadge::Conflict
    } else if x == b'D' || y == b'D' {
        GitBadge::Deleted
    } else if x == b'A' || y == b'A' || x == b'R' || x == b'C' {
        GitBadge::Added
    } else {
        GitBadge::Modified
    }
}

fn record_file(out: &mut RepoStatus, rel: &str, badge: GitBadge) {
    let clean = rel.trim_matches('/').to_owned();
    if clean.is_empty() {
        return;
    }
    if badge != GitBadge::Ignored {
        out.changed_count += 1;
    }
    out.files.insert(clean, badge);
}

/// Computes direct child name (lowercased) -> highest-severity [`GitBadge`] for entries in `dir`.
pub fn badges_in_dir(
    status: &RepoStatus,
    repo_root: &Path,
    dir: &Path,
) -> HashMap<String, GitBadge> {
    let mut out: HashMap<String, GitBadge> = HashMap::new();
    let Ok(rel_dir) = dir.strip_prefix(repo_root) else {
        return out;
    };
    let prefix = rel_dir
        .to_string_lossy()
        .replace('\\', "/")
        .trim_matches('/')
        .to_owned();
    let prefix_slash = if prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}/")
    };
    for (file_rel, &badge) in &status.files {
        let Some(sub) = file_rel.strip_prefix(&prefix_slash) else {
            continue;
        };
        let child = sub.split('/').next().unwrap_or("").to_lowercase();
        if child.is_empty() {
            continue;
        }
        // Ignored inside subfolders shouldn't bubble up over normal folders if a single ignored folder exists.
        if badge == GitBadge::Ignored && sub.contains('/') {
            continue;
        }
        out.entry(child)
            .and_modify(|cur| {
                if badge > *cur {
                    *cur = badge;
                }
            })
            .or_insert(badge);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_v2_z_status_and_computes_folder_badges() {
        let raw = b"# branch.oid deadbeef\0\
            # branch.head main\0\
            # branch.ab +2 -1\0\
            1 .M N... 100644 100644 100644 h1 h2 src/main.rs\0\
            1 A. N... 000000 100644 100644 h1 h2 src/new.rs\0\
            2 R. N... 100644 100644 100644 h1 h2 R100 src/renamed.rs\0src/old.rs\0\
            u UU N... 100644 100644 100644 100644 h1 h2 h3 src/conf.rs\0\
            ? notes.txt\0\
            ! target/\0";
        let st = parse_status_v2_z(raw);
        assert_eq!(st.branch, "main");
        assert_eq!((st.ahead, st.behind), (2, 1));
        assert_eq!(st.changed_count, 5);
        assert_eq!(st.files.get("src/main.rs"), Some(&GitBadge::Modified));
        assert_eq!(st.files.get("src/new.rs"), Some(&GitBadge::Added));
        assert_eq!(st.files.get("src/renamed.rs"), Some(&GitBadge::Added));
        assert_eq!(st.files.get("src/conf.rs"), Some(&GitBadge::Conflict));
        assert_eq!(st.files.get("notes.txt"), Some(&GitBadge::Untracked));
        assert_eq!(st.files.get("target"), Some(&GitBadge::Ignored));

        let root = Path::new(r"D:\repo");
        let root_badges = badges_in_dir(&st, root, root);
        assert_eq!(root_badges.get("src"), Some(&GitBadge::Conflict));
        assert_eq!(root_badges.get("notes.txt"), Some(&GitBadge::Untracked));
        assert_eq!(root_badges.get("target"), Some(&GitBadge::Ignored));

        let src_badges = badges_in_dir(&st, root, Path::new(r"D:\repo\src"));
        assert_eq!(src_badges.get("main.rs"), Some(&GitBadge::Modified));
        assert_eq!(src_badges.get("conf.rs"), Some(&GitBadge::Conflict));
    }
}
