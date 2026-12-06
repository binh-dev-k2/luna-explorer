//! ZIP files through Windows' own `tar.exe` (bsdtar, in System32 since Windows 10 1803):
//! compress a selection, extract into a new folder. bsdtar refuses absolute paths and `..`
//! in archives by default, so extraction stays inside the target folder.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use crate::CoreError;

const NO_WINDOW: u32 = 0x0800_0000;

fn tar() -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    Path::new(&root).join("System32").join("tar.exe")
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

fn run(cmd: &mut Command, what: &str) -> Result<(), CoreError> {
    let out = cmd
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| CoreError::InvalidPath(format!("{what}: {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    let msg = String::from_utf8_lossy(&out.stderr);
    let first = msg.lines().next().unwrap_or("failed").trim().to_owned();
    Err(CoreError::InvalidPath(format!("{what}: {first}")))
}

/// Creates `dir\<zip_name>` holding `names` (relative to `dir`). Returns the archive path.
pub fn compress(dir: &str, names: &[String], zip_name: &str) -> Result<String, CoreError> {
    let out = Path::new(dir).join(zip_name);
    let mut cmd = Command::new(tar());
    cmd.arg("-a")
        .arg("-c")
        .arg("-f")
        .arg(&out)
        .arg("-C")
        .arg(dir)
        .arg("--")
        .args(names);
    run(&mut cmd, zip_name)?;
    Ok(out.to_string_lossy().into_owned())
}

/// Validates `zip` (Zip Slip / Zip Bomb checks) and extracts its entries directly into `target`.
pub fn extract_into(zip: &Path, target: &Path) -> Result<(), CoreError> {
    let zip_s = zip.to_string_lossy();
    crate::zip_vfs::validate_archive(&zip_s)?;
    std::fs::create_dir_all(target)
        .map_err(|_| CoreError::AccessDenied(target.to_string_lossy().into_owned()))?;
    let label = zip.file_name().map_or_else(
        || "archive".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    );
    let mut cmd = Command::new(tar());
    cmd.arg("-x").arg("-f").arg(zip).arg("-C").arg(target);
    run(&mut cmd, &label)
}

/// Extracts `zip` safely (after Zip Slip / Zip Bomb checks) into a new folder next to it,
/// preserving any `Zone.Identifier` (Mark-of-the-Web) ADS onto extracted files.
pub fn extract(zip: &str) -> Result<String, CoreError> {
    let motw = std::fs::read(format!("{zip}:Zone.Identifier")).ok();
    let p = Path::new(zip);
    let dir = p
        .parent()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = p.file_stem().map_or_else(
        || "Extracted".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    );
    let target = Path::new(&dir).join(free_name(&dir, &stem, ""));
    if let Err(e) = extract_into(p, &target) {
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
        let out = extract(&zip).unwrap();
        assert_eq!(
            std::fs::read_to_string(Path::new(&out).join("docs").join("a.txt")).unwrap(),
            "hello"
        );
        assert_eq!(
            free_name(&d, &stem, "zip"),
            format!("{stem} (2).zip"),
            "no overwrite"
        );
        assert_eq!(archive_stem(&d, &["b.txt".to_owned()]), "b");
        assert_eq!(archive_stem(&d, &["docs".to_owned()]), "docs");
    }

    #[test]
    fn handles_dash_prefixed_file_names() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_string_lossy().into_owned();
        std::fs::write(dir.path().join("--version"), "hello").unwrap();
        let zip = compress(&d, &["--version".to_owned()], "dash.zip").unwrap();
        let list = Command::new(tar())
            .arg("-t")
            .arg("-f")
            .arg(&zip)
            .creation_flags(NO_WINDOW)
            .output()
            .unwrap();
        assert!(list.status.success());
        let listed = String::from_utf8_lossy(&list.stdout);
        assert!(
            listed.lines().any(|line| line.trim() == "--version"),
            "expected --version in archive listing, got: {listed}"
        );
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
