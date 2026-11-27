use crate::error::AppError;
use crate::shell::default_explorer_clsid::{THIS_PC_CLSID, WIN_E_HOME_CLSID};
use std::path::Path;
use std::process::Command;

/// Environment guard set when forwarding virtual shell paths to `explorer.exe` to prevent recursion.
pub const FORWARD_GUARD_ENV: &str = "LUNA_EXPLORER_FORWARDED";
/// Synthetic navigation target emitted to open the Home/Drives tab.
pub const HOME_TAB_TARGET: &str = "luna://home";

/// Classified CLI intent parsed before launching or forwarding in `main.rs` / `lib.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchAction {
    CleanupDefaultExplorer,
    EnableDefaultExplorer,
    OpenHome,
    ForwardToExplorer(String),
    OpenDir(String),
    None,
}

/// Rewrites Home CLSID `{52205fd8-...}` references to native This PC `{20D04FE0-...}` before invoking `explorer.exe`.
pub fn sanitize_explorer_forward_target(raw: &str) -> String {
    let clean = raw.trim().trim_matches('"').trim();
    let lower = clean.to_ascii_lowercase();
    let home_lower = WIN_E_HOME_CLSID.to_ascii_lowercase();
    if let Some(pos) = lower.find(&home_lower) {
        let mut out = String::with_capacity(clean.len());
        out.push_str(&clean[..pos]);
        out.push_str(THIS_PC_CLSID);
        out.push_str(&clean[pos + WIN_E_HOME_CLSID.len()..]);
        return out;
    }
    let bare_home = &home_lower[1..home_lower.len() - 1];
    let bare_pc = &THIS_PC_CLSID[1..THIS_PC_CLSID.len() - 1];
    if let Some(pos) = lower.find(bare_home) {
        let mut out = String::with_capacity(clean.len());
        out.push_str(&clean[..pos]);
        out.push_str(bare_pc);
        out.push_str(&clean[pos + bare_home.len()..]);
        return out;
    }
    clean.to_owned()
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
    if items
        .iter()
        .any(|s| s.trim().eq_ignore_ascii_case("--home"))
    {
        return LaunchAction::OpenHome;
    }
    for raw in &items {
        if is_virtual_shell_arg(raw) {
            return LaunchAction::ForwardToExplorer(sanitize_explorer_forward_target(raw));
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

/// Extracts a launch navigation target (`OpenDir` path or `HOME_TAB_TARGET` for `--home`).
pub fn extract_launch_dir_from_args<I, S>(args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    match classify_launch_args(args) {
        LaunchAction::OpenDir(dir) => Some(dir),
        LaunchAction::OpenHome => Some(HOME_TAB_TARGET.to_owned()),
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
    let safe_target = sanitize_explorer_forward_target(target);
    launcher(&safe_target)?;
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
            classify_launch_args(["luna.exe", "--home"]),
            LaunchAction::OpenHome
        );
        assert_eq!(
            extract_launch_dir_from_args(["luna.exe", "--HOME"]).as_deref(),
            Some(super::HOME_TAB_TARGET)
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

    #[test]
    fn forward_never_emits_home_clsid_and_falls_back_to_this_pc() {
        let cases = [
            "::{52205fd8-5dfb-447d-801a-d0b52f2e83e1}",
            "::{52205FD8-5DFB-447D-801A-D0B52F2E83E1}",
            "shell:::{52205fd8-5dfb-447d-801a-d0b52f2e83e1}",
        ];
        for raw in cases {
            let mut emitted = Vec::new();
            let action = classify_launch_args(["luna-explorer.exe", raw]);
            let LaunchAction::ForwardToExplorer(classified) = action else {
                panic!("expected ForwardToExplorer for {raw}, got {action:?}");
            };
            assert!(
                !classified.to_ascii_lowercase().contains("52205fd8"),
                "classified target must never contain Home CLSID: {classified}"
            );
            assert!(classified.contains("20D04FE0-3AEA-1069-A2D8-08002B30309D"));

            let outcome = forward_virtual_with_guard(raw, false, |arg| {
                emitted.push(arg.to_owned());
                Ok(())
            })
            .expect("forward sanitize");
            assert_eq!(outcome, ForwardOutcome::Forwarded);
            assert_eq!(emitted.len(), 1);
            assert!(
                !emitted[0].to_ascii_lowercase().contains("52205fd8"),
                "outgoing explorer.exe arg must never contain Home CLSID: {}",
                emitted[0]
            );
            assert!(emitted[0].contains("20D04FE0-3AEA-1069-A2D8-08002B30309D"));
        }
    }
}
