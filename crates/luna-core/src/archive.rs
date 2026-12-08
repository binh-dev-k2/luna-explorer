//! Multi-format archive compression and extraction: ZIP (`tar.exe` / `bsdtar`),
//! `.7z` (`7z.exe` if installed), and `.rar` (`UnRAR.exe` / `Rar.exe` / `WinRAR.exe` / `7z.exe`).

#[path = "archive_cmd.rs"]
mod cmd;

use std::path::Path;
use std::process::Command;

use crate::CoreError;
pub use cmd::{detect_7z, detect_rar, detect_unrar, is_password_error};
use cmd::{extract_with_7z_tool, extract_with_rar_tool, rar_pw_arg, run, tar_exe};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    SevenZ,
    Rar,
}

impl ArchiveFormat {
    pub const fn ext(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::SevenZ => "7z",
            Self::Rar => "rar",
        }
    }
}

pub fn is_archive_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "zst" | "tgz" | "tbz2" | "txz"
    )
}

/// `name.ext`, or `name (2).ext`… so nothing is overwritten.
pub fn free_name(dir: &str, stem: &str, ext: &str) -> String {
    let dot = if ext.is_empty() {
        String::new()
    } else {
        format!(".{ext}")
    };
    (1..1000)
        .map(|n| {
            if n == 1 {
                format!("{stem}{dot}")
            } else {
                format!("{stem} ({n}){dot}")
            }
        })
        .find(|name| !Path::new(dir).join(name).exists())
        .unwrap_or_else(|| format!("{stem}{dot}"))
}

/// Name for an archive of `names`: the item's own name for one item, else the folder's.
pub fn archive_stem(dir: &str, names: &[String]) -> String {
    match names {
        [one] => {
            let p = Path::new(one);
            let is_dir = Path::new(dir).join(one).is_dir();
            if is_dir {
                one.clone()
            } else {
                p.file_stem()
                    .map_or_else(|| one.clone(), |s| s.to_string_lossy().into_owned())
            }
        }
        _ => Path::new(dir).file_name().map_or_else(
            || "Archive".to_owned(),
            |s| s.to_string_lossy().into_owned(),
        ),
    }
}

/// Creates `dir\<zip_name>` holding `names` (relative to `dir`). Returns the archive path.
pub fn compress(dir: &str, names: &[String], zip_name: &str) -> Result<String, CoreError> {
    compress_with(dir, names, zip_name, ArchiveFormat::Zip)
}

/// Compresses `names` inside `dir` into `archive_name` using the requested format.
pub fn compress_with(
    dir: &str,
    names: &[String],
    archive_name: &str,
    fmt: ArchiveFormat,
) -> Result<String, CoreError> {
    let out = Path::new(dir).join(archive_name);
    match fmt {
        ArchiveFormat::Zip => {
            let mut cmd = Command::new(tar_exe());
            cmd.arg("-a")
                .arg("-c")
                .arg("-f")
                .arg(&out)
                .arg("-C")
                .arg(dir)
                .arg("--")
                .args(names);
            run(&mut cmd, archive_name)?;
        }
        ArchiveFormat::SevenZ => {
            let exe = detect_7z().ok_or_else(|| {
                CoreError::InvalidPath("7-Zip (7z.exe) is not installed".to_owned())
            })?;
            let mut cmd = Command::new(exe);
            cmd.current_dir(dir)
                .arg("a")
                .arg("-t7z")
                .arg("--")
                .arg(&out)
                .args(names);
            run(&mut cmd, archive_name)?;
        }
        ArchiveFormat::Rar => {
            let exe = detect_rar().ok_or_else(|| {
                CoreError::InvalidPath("WinRAR (Rar.exe) is not installed".to_owned())
            })?;
            let mut cmd = Command::new(&exe);
            cmd.current_dir(dir).arg("a").arg("-ep1").arg("-r");
            if exe
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("WinRAR.exe"))
            {
                cmd.arg("-ibck");
            }
            cmd.arg("--").arg(&out).args(names);
            run(&mut cmd, archive_name)?;
        }
    }
    Ok(out.to_string_lossy().into_owned())
}

/// Validates and extracts an archive into `target` (`.zip`/`.tar*` via bsdtar, `.7z`/`.rar` via UnRAR/7z/WinRAR).
pub fn extract_into(archive: &Path, target: &Path) -> Result<(), CoreError> {
    extract_into_with_password(archive, target, None)
}

/// Extracts an archive into `target`, passing an optional password non-interactively.
pub fn extract_into_with_password(
    archive: &Path,
    target: &Path,
    password: Option<&str>,
) -> Result<(), CoreError> {
    let ext = archive
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "zip" {
        crate::zip_vfs::validate_archive(&archive.to_string_lossy())?;
    }
    std::fs::create_dir_all(target)
        .map_err(|_| CoreError::AccessDenied(target.to_string_lossy().into_owned()))?;
    let label = archive.file_name().map_or_else(
        || "archive".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    );
    match ext.as_str() {
        "7z" => {
            let exe = detect_7z().ok_or_else(|| {
                CoreError::InvalidPath("7-Zip (7z.exe) is required for .7z archives".to_owned())
            })?;
            extract_with_7z_tool(&exe, archive, target, password, &label)?;
        }
        "rar" => {
            if let Some(exe) = detect_unrar() {
                extract_with_rar_tool(&exe, archive, target, password, &label)?;
            } else if let Some(exe) = detect_7z() {
                extract_with_7z_tool(&exe, archive, target, password, &label)?;
            } else {
                return Err(CoreError::InvalidPath(
                    "WinRAR / UnRAR or 7-Zip is required for .rar archives".to_owned(),
                ));
            }
        }
        "zip" => {
            if password.is_none() {
                let mut cmd = Command::new(tar_exe());
                cmd.arg("-x").arg("-f").arg(archive).arg("-C").arg(target);
                if run(&mut cmd, &label).is_ok() {
                    return Ok(());
                } else if let Some(exe) = detect_7z() {
                    extract_with_7z_tool(&exe, archive, target, None, &label)?;
                    return Ok(());
                } else if let Some(exe) = detect_unrar() {
                    extract_with_rar_tool(&exe, archive, target, None, &label)?;
                    return Ok(());
                } else {
                    let mut retry = Command::new(tar_exe());
                    retry.arg("-x").arg("-f").arg(archive).arg("-C").arg(target);
                    run(&mut retry, &label)?;
                }
            } else if let Some(exe) = detect_7z() {
                extract_with_7z_tool(&exe, archive, target, password, &label)?;
            } else if let Some(exe) = detect_unrar() {
                extract_with_rar_tool(&exe, archive, target, password, &label)?;
            } else {
                return Err(CoreError::InvalidPath(
                    "7-Zip or WinRAR is required to extract password-protected .zip archives"
                        .to_owned(),
                ));
            }
        }
        _ => {
            let mut cmd = Command::new(tar_exe());
            cmd.arg("-x").arg("-f").arg(archive).arg("-C").arg(target);
            run(&mut cmd, &label)?;
        }
    }
    Ok(())
}

/// Lists relative paths inside an archive (for Smart Extract planning and previews).
pub fn list_entries(archive: &Path) -> Result<Vec<String>, CoreError> {
    let ext = archive
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let label = archive.file_name().map_or_else(
        || "archive".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    );
    if ext == "zip" {
        let mut cmd = Command::new(tar_exe());
        cmd.arg("-t").arg("-f").arg(archive);
        let out = run(&mut cmd, &label)?;
        return Ok(out
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(|l| l.replace('\\', "/"))
            .collect());
    }
    if let Some(exe) = detect_7z() {
        let mut cmd = Command::new(exe);
        cmd.arg("l")
            .arg("-slt")
            .arg("-ba")
            .arg("-p-")
            .arg("--")
            .arg(archive);
        let out = run(&mut cmd, &label)?;
        let mut paths = Vec::new();
        for line in out.lines() {
            if let Some(p) = line.strip_prefix("Path = ") {
                let clean = p.trim().replace('\\', "/");
                if !clean.is_empty() {
                    paths.push(clean);
                }
            }
        }
        return Ok(paths);
    }
    if ext == "rar" {
        if let Some(exe) = detect_unrar() {
            let mut cmd = Command::new(exe);
            cmd.arg("lb").arg(rar_pw_arg(None)).arg("--").arg(archive);
            let out = run(&mut cmd, &label)?;
            return Ok(out
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(|l| l.replace('\\', "/"))
                .collect());
        }
    }
    Err(CoreError::InvalidPath(format!(
        "Archive listing requires 7-Zip for .{ext}"
    )))
}

/// Extracts archive safely into a new folder next to it, preserving `Zone.Identifier` ADS.
pub fn extract(archive_path: &str) -> Result<String, CoreError> {
    extract_with_password(archive_path, None)
}

/// Extracts archive into a new folder next to it using an optional password.
pub fn extract_with_password(
    archive_path: &str,
    password: Option<&str>,
) -> Result<String, CoreError> {
    let motw = std::fs::read(format!("{archive_path}:Zone.Identifier")).ok();
    let p = Path::new(archive_path);
    let dir = p
        .parent()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = p.file_stem().map_or_else(
        || "Extracted".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    );
    let target = Path::new(&dir).join(free_name(&dir, &stem, ""));
    if let Err(e) = extract_into_with_password(p, &target, password) {
        let _ = std::fs::remove_dir_all(&target);
        return Err(e);
    }
    if let Some(zone) = motw {
        propagate_motw(&target, &zone);
    }
    Ok(target.to_string_lossy().into_owned())
}

fn propagate_motw(dir: &Path, zone: &[u8]) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let path = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            propagate_motw(&path, zone);
        } else {
            let ads = format!("{}:Zone.Identifier", path.display());
            let _ = std::fs::write(ads, zone);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compresses_and_extracts_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_string_lossy().into_owned();
        std::fs::create_dir(dir.path().join("docs")).unwrap();
        std::fs::write(dir.path().join("docs").join("a.txt"), "hello").unwrap();
        std::fs::write(dir.path().join("b.txt"), "world").unwrap();
        let names = vec!["docs".to_owned(), "b.txt".to_owned()];
        let stem = archive_stem(&d, &names);
        let zip_name = free_name(&d, &stem, "zip");
        let zip = compress(&d, &names, &zip_name).unwrap();
        assert!(Path::new(&zip).exists());
        let listed = list_entries(Path::new(&zip)).unwrap();
        assert!(listed.iter().any(|p| p.contains("a.txt")));
        let out = extract(&zip).unwrap();
        assert_eq!(
            std::fs::read_to_string(Path::new(&out).join("docs").join("a.txt")).unwrap(),
            "hello"
        );
        assert_eq!(free_name(&d, &stem, "zip"), format!("{stem} (2).zip"));
        assert_eq!(archive_stem(&d, &["b.txt".to_owned()]), "b");
        assert_eq!(archive_stem(&d, &["docs".to_owned()]), "docs");
        assert!(is_archive_ext("RAR") && is_archive_ext("7z") && !is_archive_ext("png"));
    }

    #[test]
    fn handles_dash_prefixed_file_names() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_string_lossy().into_owned();
        std::fs::write(dir.path().join("--version"), "hello").unwrap();
        let zip = compress(&d, &["--version".to_owned()], "dash.zip").unwrap();
        let listed = list_entries(Path::new(&zip)).unwrap();
        assert!(listed.iter().any(|line| line.trim() == "--version"));
    }

    #[test]
    fn extract_preserves_motw_zone_identifier() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_string_lossy().into_owned();
        std::fs::write(dir.path().join("payload.txt"), "safe").unwrap();
        let zip = compress(&d, &["payload.txt".to_owned()], "web.zip").unwrap();
        let zone = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        let _ = std::fs::write(format!("{zip}:Zone.Identifier"), zone);
        let out = extract(&zip).unwrap();
        let extracted_ads = std::fs::read(format!(
            "{}:Zone.Identifier",
            Path::new(&out).join("payload.txt").display()
        ));
        if std::fs::read(format!("{zip}:Zone.Identifier")).is_ok() {
            assert_eq!(extracted_ads.unwrap().as_slice(), zone);
        }
    }
}
