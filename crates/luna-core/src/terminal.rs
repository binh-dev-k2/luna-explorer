//! Windows Terminal read-only profile discovery (`settings.json`) and admin/user launch.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use crate::path::to_wide_z;
use crate::CoreError;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NEW_CONSOLE: u32 = 0x10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalKind {
    WindowsTerminalProfile,
    PowerShell,
    Cmd,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalProfile {
    pub name: String,
    pub kind: TerminalKind,
    pub wt_available: bool,
}

/// Discovers installed Windows Terminal profiles (read-only) plus PowerShell / cmd fallbacks.
pub fn discover_profiles() -> Vec<TerminalProfile> {
    let wt_installed = has_wt();
    let mut out = Vec::new();
    for path in wt_settings_paths() {
        if let Ok(json) = std::fs::read_to_string(&path) {
            out.extend(parse_wt_settings(&json, wt_installed));
            break;
        }
    }
    if !out
        .iter()
        .any(|p| p.name.to_ascii_lowercase().contains("powershell"))
    {
        out.push(TerminalProfile {
            name: "PowerShell".into(),
            kind: TerminalKind::PowerShell,
            wt_available: wt_installed,
        });
    }
    if !out
        .iter()
        .any(|p| p.name.to_ascii_lowercase().contains("command prompt"))
    {
        out.push(TerminalProfile {
            name: "Command Prompt".into(),
            kind: TerminalKind::Cmd,
            wt_available: wt_installed,
        });
    }
    out
}

fn wt_settings_paths() -> Vec<PathBuf> {
    let Some(la) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    vec![
        la.join(r"Packages\Microsoft.WindowsTerminal_8wekyb3d8bbwe\LocalState\settings.json"),
        la.join(
            r"Packages\Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe\LocalState\settings.json",
        ),
        la.join(r"Microsoft\Windows Terminal\settings.json"),
    ]
}

fn has_wt() -> bool {
    if let Some(la) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        if la.join(r"Microsoft\WindowsApps\wt.exe").exists() {
            return true;
        }
    }
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join("wt.exe").exists()))
        .unwrap_or(false)
}

/// Extracts non-hidden profile objects from Windows Terminal's `settings.json` text.
pub fn parse_wt_settings(json: &str, wt_available: bool) -> Vec<TerminalProfile> {
    let stripped = strip_json_comments(json);
    let Some(profiles_pos) = find_json_key(&stripped, "profiles") else {
        return Vec::new();
    };
    let after_profiles = &stripped[profiles_pos..];
    let Some(list_pos) = find_json_key(after_profiles, "list") else {
        return Vec::new();
    };
    let slice = &after_profiles[list_pos..];
    let Some(arr_start) = slice.find('[') else {
        return Vec::new();
    };
    let Some(arr_body) = balanced_segment(&slice[arr_start..], '[', ']') else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut i = 0usize;
    let bytes = arr_body.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if let Some(obj) = balanced_segment(&arr_body[i..], '{', '}') {
                if !is_json_true(obj, "hidden") {
                    if let Some(name) = extract_json_string(obj, "name") {
                        if !name.is_empty()
                            && !out
                                .iter()
                                .any(|p: &TerminalProfile| p.name.eq_ignore_ascii_case(&name))
                        {
                            out.push(TerminalProfile {
                                name,
                                kind: TerminalKind::WindowsTerminalProfile,
                                wt_available,
                            });
                        }
                    }
                }
                i += obj.len();
                continue;
            }
        }
        i += 1;
    }
    out
}

pub fn launch_profile(
    owner: HWND,
    profile: Option<&TerminalProfile>,
    dir: &str,
    admin: bool,
) -> Result<(), CoreError> {
    if admin {
        return launch_admin(owner, profile, dir);
    }
    if let Some(p) = profile {
        if p.wt_available
            && p.kind == TerminalKind::WindowsTerminalProfile
            && Command::new("wt.exe")
                .arg("-p")
                .arg(&p.name)
                .arg("-d")
                .arg(dir)
                .spawn()
                .is_ok()
        {
            return Ok(());
        }
        match p.kind {
            TerminalKind::Cmd => {
                return Command::new("cmd.exe")
                    .arg("/K")
                    .current_dir(dir)
                    .creation_flags(CREATE_NEW_CONSOLE)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| CoreError::InvalidPath(e.to_string()));
            }
            TerminalKind::PowerShell | TerminalKind::WindowsTerminalProfile => {}
        }
    }
    if Command::new("wt.exe").arg("-d").arg(dir).spawn().is_ok() {
        return Ok(());
    }
    Command::new("powershell.exe")
        .arg("-NoExit")
        .current_dir(dir)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(|_| ())
        .map_err(|e| CoreError::InvalidPath(e.to_string()))
}

fn launch_admin(
    owner: HWND,
    profile: Option<&TerminalProfile>,
    dir: &str,
) -> Result<(), CoreError> {
    let use_wt = profile.is_some_and(|p| p.wt_available);
    let (exe, args) = if use_wt {
        if let Some(p) = profile.filter(|p| p.kind == TerminalKind::WindowsTerminalProfile) {
            ("wt.exe", format!("-p \"{}\" -d \"{}\"", p.name, dir))
        } else {
            ("wt.exe", format!("-d \"{dir}\""))
        }
    } else if profile.is_some_and(|p| p.kind == TerminalKind::Cmd) {
        ("cmd.exe", format!("/K cd /d \"{}\"", dir))
    } else {
        (
            "powershell.exe",
            format!("-NoExit -WorkingDirectory \"{}\"", dir),
        )
    };
    let exe_w = to_wide_z(exe);
    let args_w = to_wide_z(&args);
    let dir_w = to_wide_z(dir);
    // SAFETY: Standard UAC prompt (`runas`) with NUL-terminated strings.
    let h = unsafe {
        ShellExecuteW(
            Some(owner),
            w!("runas"),
            PCWSTR(exe_w.as_ptr()),
            PCWSTR(args_w.as_ptr()),
            PCWSTR(dir_w.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    if (h.0 as usize) <= 32 {
        return Err(CoreError::AccessDenied("Admin terminal cancelled".into()));
    }
    Ok(())
}

fn strip_json_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    let mut in_str = false;
    let mut esc = false;
    while let Some(c) = chars.next() {
        if in_str {
            out.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
        } else if c == '/' && chars.peek() == Some(&'/') {
            for ch in chars.by_ref() {
                if ch == '\n' {
                    out.push('\n');
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn find_json_key(s: &str, key: &str) -> Option<usize> {
    let needle = format!("\"{key}\"");
    s.find(&needle).map(|i| i + needle.len())
}

fn balanced_segment(s: &str, open: char, close: char) -> Option<&str> {
    let mut depth = 0usize;
    let mut in_str = false;
    let mut esc = false;
    for (i, c) in s.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        if c == '"' {
            in_str = true;
        } else if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(&s[..=i]);
            }
        }
    }
    None
}

fn extract_json_string(obj: &str, key: &str) -> Option<String> {
    let idx = find_json_key(obj, key)?;
    let rest = obj[idx..].trim_start();
    let after_colon = rest.strip_prefix(':')?.trim_start();
    let content = after_colon.strip_prefix('"')?;
    let mut out = String::new();
    let mut esc = false;
    for c in content.chars() {
        if esc {
            out.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

fn is_json_true(obj: &str, key: &str) -> bool {
    let Some(idx) = find_json_key(obj, key) else {
        return false;
    };
    obj[idx..]
        .trim_start()
        .strip_prefix(':')
        .is_some_and(|r| r.trim_start().starts_with("true"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wt_profiles_filtering_hidden_and_comments() {
        let json = r#"{
            // comment ignored
            "profiles": {
                "list": [
                    { "name": "PowerShell 7", "hidden": false },
                    { "name": "Azure Cloud Shell", "hidden": true },
                    { "name": "Ubuntu-24.04" }
                ]
            }
        }"#;
        let list = parse_wt_settings(json, true);
        let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["PowerShell 7", "Ubuntu-24.04"]);
    }
}
