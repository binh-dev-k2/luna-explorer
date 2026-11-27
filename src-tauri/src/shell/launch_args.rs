use crate::error::AppError;
use std::path::Path;
use std::process::Command;

/// Environment guard set when forwarding virtual shell paths to `explorer.exe` to prevent recursion.
pub const FORWARD_GUARD_ENV: &str = "LUNA_EXPLORER_FORWARDED";

/// Classified CLI intent parsed before launching or forwarding in `main.rs` / `lib.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchAction {
    CleanupDefaultExplorer,
    EnableDefaultExplorer,
    ForwardToExplorer(String),
    OpenDir(String),
    None,
}

/// Outcome of forwarding a virtual shell target (`::{CLSID}` or `shell:`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForwardOutcome {
    Forwarded,
    GuardedLoopPrevented,
}

/// Returns `true` for Windows virtual shell namespace targets such as `::{CLSID}` or `shell:...`.
pub fn is_virtual_shell_arg(raw: &str) -> bool {
    let clean = raw.trim().trim_matches('"').trim();
    clean.starts_with("::{") || clean.to_ascii_lowercase().starts_with("shell:")
}

/// Normalizes a raw CLI folder argument, repairing `"C:\"` escaping (`C:"` -> `C:\`).
pub fn normalize_cli_folder_arg(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.starts_with('/')
        || is_virtual_shell_arg(trimmed)
    {
        return None;
    }
    let unquoted = trimmed.trim_matches('"').trim();
    if unquoted.is_empty() {
        return None;
    }
    let bytes = unquoted.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Some(format!("{}\\", unquoted.to_ascii_uppercase()));
    }
    Some(unquoted.to_owned())
}

/// Classifies command-line arguments to decide between cleanup, virtual forwarding, directory open, or default startup.
pub fn classify_launch_args<I, S>(args: I) -> LaunchAction
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let items: Vec<String> = args
        .into_iter()
        .skip(1)
        .map(|s| s.as_ref().to_owned())
        .collect();
    if items
        .iter()
        .any(|s| s.trim().eq_ignore_ascii_case("--cleanup-default-explorer"))
    {
        return LaunchAction::CleanupDefaultExplorer;
    }
    if items
        .iter()
        .any(|s| s.trim().eq_ignore_ascii_case("--enable-default-explorer"))
    {
        return LaunchAction::EnableDefaultExplorer;
    }
    for raw in &items {
        if is_virtual_shell_arg(raw) {
            return LaunchAction::ForwardToExplorer(raw.trim().trim_matches('"').to_owned());
        }
        let Some(candidate) = normalize_cli_folder_arg(raw) else {
            continue;
        };
        let path = Path::new(&candidate);
        if path.is_dir() {
            return LaunchAction::OpenDir(candidate);
        }
        if path.is_file() {
            if let Some(parent) = path.parent() {
                let p = parent.to_string_lossy().into_owned();
                if !p.is_empty() {
                    return LaunchAction::OpenDir(p);
                }
            }
        }
    }
    LaunchAction::None
}

/// Extracts a normal filesystem directory path from process arguments, ignoring flags and virtual targets.
pub fn extract_launch_dir_from_args<I, S>(args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    match classify_launch_args(args) {
        LaunchAction::OpenDir(dir) => Some(dir),
        _ => None,
    }
}

/// Forwards a virtual shell target unless the loop-prevention guard is already set.
pub fn forward_virtual_with_guard<F>(
    target: &str,
    already_forwarded: bool,
    mut launcher: F,
) -> Result<ForwardOutcome, AppError>
where
    F: FnMut(&str) -> Result<(), AppError>,
{
    if already_forwarded {
        return Ok(ForwardOutcome::GuardedLoopPrevented);
    }
    launcher(target)?;
    Ok(ForwardOutcome::Forwarded)
}

/// Delegates `::{CLSID}` or `shell:` targets to native `explorer.exe` with recursion protection.
pub fn forward_to_explorer(target: &str) -> Result<ForwardOutcome, AppError> {
    let already_forwarded = std::env::var_os(FORWARD_GUARD_ENV).is_some();
    forward_virtual_with_guard(target, already_forwarded, |arg| {
        Command::new("explorer.exe")
            .arg(arg)
            .env(FORWARD_GUARD_ENV, "1")
            .spawn()
            .map(|_| ())
            .map_err(|e| AppError::Internal(e.to_string()))
    })
}

#[cfg(test)]
mod tests {
    use super::{
        classify_launch_args, extract_launch_dir_from_args, forward_virtual_with_guard,
        is_virtual_shell_arg, normalize_cli_folder_arg, ForwardOutcome, LaunchAction,
    };
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn classifies_virtual_clsid_shell_and_cli_flags() {
        assert!(is_virtual_shell_arg(
            "::{645FF040-5081-101B-9F08-00AA002F954E}"
        ));
        assert!(is_virtual_shell_arg("\"shell:RecycleBinFolder\""));
        assert!(is_virtual_shell_arg("SHELL:Desktop"));
        assert!(!is_virtual_shell_arg(r"C:\Windows"));

        assert_eq!(normalize_cli_folder_arg("C:\"").as_deref(), Some(r"C:\"));
        assert_eq!(normalize_cli_folder_arg("d:").as_deref(), Some(r"D:\"));
        assert_eq!(normalize_cli_folder_arg("shell:Desktop"), None);
        assert_eq!(
            classify_launch_args(["luna.exe", "--cleanup-default-explorer"]),
            LaunchAction::CleanupDefaultExplorer
        );
        assert_eq!(
            classify_launch_args(["luna.exe", "--enable-default-explorer"]),
            LaunchAction::EnableDefaultExplorer
        );
        assert_eq!(
            classify_launch_args(["luna.exe", "::{645FF040-5081-101B-9F08-00AA002F954E}"]),
            LaunchAction::ForwardToExplorer("::{645FF040-5081-101B-9F08-00AA002F954E}".to_owned())
        );

        let dir = tempdir().expect("tempdir");
        let file = dir.path().join("notes.txt");
        fs::write(&file, b"ok").expect("write");
        let dir_str = dir.path().to_string_lossy().into_owned();
        let file_str = file.to_string_lossy().into_owned();
        assert_eq!(
            extract_launch_dir_from_args(["luna.exe", "--minimized", &dir_str]),
            Some(dir_str.clone())
        );
        assert_eq!(
            extract_launch_dir_from_args(["luna.exe", &file_str]),
            Some(dir_str)
        );
    }

    #[test]
    fn virtual_forward_never_loops_infinitely() {
        for virtual_arg in [
            "::{645FF040-5081-101B-9F08-00AA002F954E}",
            "shell:RecycleBinFolder",
        ] {
            let mut launch_count = 0usize;
            let mut env_guard_set = false;
            for hop in 0..5 {
                let action = classify_launch_args(["luna-explorer.exe", virtual_arg]);
                match action {
                    LaunchAction::ForwardToExplorer(target) => {
                        let outcome = forward_virtual_with_guard(&target, env_guard_set, |_| {
                            launch_count += 1;
                            env_guard_set = true;
                            Ok(())
                        })
                        .expect("forward");
                        if hop == 0 {
                            assert_eq!(outcome, ForwardOutcome::Forwarded);
                        } else {
                            assert_eq!(outcome, ForwardOutcome::GuardedLoopPrevented);
                        }
                    }
                    other => panic!("unexpected launch action: {other:?}"),
                }
            }
            assert_eq!(
                launch_count, 1,
                "virtual shell forwarding must halt after 1 hop to prevent infinite loop"
            );
        }
    }
}
