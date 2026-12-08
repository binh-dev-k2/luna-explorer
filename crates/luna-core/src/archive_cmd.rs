//! External archive tool discovery (`tar.exe`, `7z.exe`, `UnRAR.exe`, `Rar.exe`, `WinRAR.exe`),
//! non-interactive invocation helpers, and password/error detection.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::CoreError;

const NO_WINDOW: u32 = 0x0800_0000;

pub fn tar_exe() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    Path::new(&root).join("System32").join("tar.exe")
}

fn find_program(candidates: &[&str], pf_rels: &[&str]) -> Option<PathBuf> {
    for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"] {
        if let Some(base) = std::env::var_os(env_key) {
            for rel in pf_rels {
                let p = Path::new(&base).join(rel);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in candidates {
                let p = dir.join(name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Detects installed `7z.exe` (read-only Program Files / PATH lookup).
pub fn detect_7z() -> Option<PathBuf> {
    find_program(&["7z.exe"], &[r"7-Zip\7z.exe"])
}

/// Detects installed `Rar.exe` / `WinRAR.exe` for creating `.rar` archives.
pub fn detect_rar() -> Option<PathBuf> {
    find_program(
        &["Rar.exe", "WinRAR.exe"],
        &[r"WinRAR\Rar.exe", r"WinRAR\WinRAR.exe"],
    )
}

/// Detects installed console/GUI RAR extractor (`UnRAR.exe` preferred over `Rar.exe` / `WinRAR.exe`).
pub fn detect_unrar() -> Option<PathBuf> {
    find_program(
        &["UnRAR.exe", "Rar.exe", "WinRAR.exe"],
        &[r"WinRAR\UnRAR.exe", r"WinRAR\Rar.exe", r"WinRAR\WinRAR.exe"],
    )
}

pub fn run(cmd: &mut Command, what: &str) -> Result<String, CoreError> {
    let out = cmd
        .stdin(Stdio::null())
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| CoreError::InvalidPath(format!("{what}: {e}")))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let msg = String::from_utf8_lossy(&out.stderr);
    let alt = String::from_utf8_lossy(&out.stdout);
    let best = msg
        .lines()
        .chain(alt.lines())
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("RAR ") && !l.starts_with("UNRAR "))
        .or_else(|| {
            msg.lines()
                .chain(alt.lines())
                .map(str::trim)
                .find(|l| !l.is_empty())
        })
        .unwrap_or("failed");
    Err(CoreError::InvalidPath(format!("{what}: {best}")))
}

/// Returns `true` when an archive command failed because a password is missing or wrong.
pub fn is_password_error(msg: &str) -> bool {
    let lc = msg.to_ascii_lowercase();
    lc.contains("incorrect password")
        || lc.contains("wrong password")
        || lc.contains("encrypted")
        || lc.contains("passphrase")
        || lc.contains("enter password")
        || lc.contains("password required")
}

pub fn rar_pw_arg(password: Option<&str>) -> String {
    match password {
        Some(pw) if !pw.is_empty() => format!("-p{pw}"),
        _ => "-p-".to_owned(),
    }
}

pub fn extract_with_rar_tool(
    exe: &Path,
    archive: &Path,
    target: &Path,
    password: Option<&str>,
    label: &str,
) -> Result<(), CoreError> {
    let mut cmd = Command::new(exe);
    cmd.arg("x").arg("-y").arg(rar_pw_arg(password));
    if exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("WinRAR.exe"))
    {
        cmd.arg("-ibck");
    }
    cmd.arg("--")
        .arg(archive)
        .arg(format!("{}\\", target.display()));
    run(&mut cmd, label).map(|_| ())
}

pub fn extract_with_7z_tool(
    exe: &Path,
    archive: &Path,
    target: &Path,
    password: Option<&str>,
    label: &str,
) -> Result<(), CoreError> {
    let mut cmd = Command::new(exe);
    cmd.arg("x")
        .arg("-y")
        .arg(rar_pw_arg(password))
        .arg(format!("-o{}", target.display()))
        .arg("--")
        .arg(archive);
    run(&mut cmd, label).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{is_password_error, rar_pw_arg};

    #[test]
    fn detects_password_errors_and_formats_pw_flags() {
        assert!(is_password_error(
            "24122024.rar: Incorrect password for D:\\Download\\24122024.rar"
        ));
        assert!(is_password_error("Archive encrypted with wrong password"));
        assert!(!is_password_error("Unexpected end of archive"));
        assert_eq!(rar_pw_arg(None), "-p-");
        assert_eq!(rar_pw_arg(Some("")), "-p-");
        assert_eq!(rar_pw_arg(Some("s3cr3t")), "-ps3cr3t");
    }
}
