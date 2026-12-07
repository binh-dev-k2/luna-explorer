//! Per-user install without admin rights: the exe goes to `%LOCALAPPDATA%\Programs\Luna`,
//! a Start-menu shortcut is created and an entry appears in Settings > Apps (HKCU), whose
//! uninstall runs `luna.exe --uninstall`.

use std::path::{Path, PathBuf};

use crate::path::to_wide_z;
use crate::{winreg, CoreError};
use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

pub const APP_NAME: &str = "Luna Explorer";
pub const INSTALL_ARG: &str = "--install";
pub const UNINSTALL_ARG: &str = "--uninstall";
/// Real uninstall entry (tests use their own key).
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaExplorer";

/// Where an install puts things.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub dir: PathBuf,
    pub shortcut: PathBuf,
    pub uninstall_key: String,
}

impl Layout {
    /// The real per-user locations (honoring any previously registered `InstallLocation`).
    pub fn user() -> Option<Self> {
        let local = std::env::var_os("LOCALAPPDATA")?;
        let roaming = std::env::var_os("APPDATA")?;
        let dir = winreg::get_str(UNINSTALL_KEY, Some("InstallLocation"))
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(local).join("Programs").join("Luna"));
        Some(Self {
            dir,
            shortcut: PathBuf::from(roaming)
                .join(r"Microsoft\Windows\Start Menu\Programs")
                .join(format!("{APP_NAME}.lnk")),
            uninstall_key: UNINSTALL_KEY.to_owned(),
        })
    }

    pub fn exe(&self) -> PathBuf {
        self.dir.join("luna.exe")
    }

    /// `true` when `exe` is the installed copy.
    pub fn is_installed_exe(&self, exe: &Path) -> bool {
        exe.parent()
            .zip(Some(self.dir.as_path()))
            .is_some_and(|(a, b)| {
                a.to_string_lossy()
                    .eq_ignore_ascii_case(&b.to_string_lossy())
            })
    }

    /// `true` when an install exists (its uninstall entry is registered).
    pub fn is_installed(&self) -> bool {
        winreg::get_str(&self.uninstall_key, Some("DisplayName")).is_some()
    }
}

pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Luna"))
}

fn io(e: std::io::Error, what: &Path) -> CoreError {
    CoreError::from_win32(
        e.raw_os_error().unwrap_or(0) as u32,
        &what.to_string_lossy(),
    )
}

fn copy_replacing_locked(src: &Path, dst: &Path) -> Result<(), CoreError> {
    if !dst.exists() {
        return std::fs::copy(src, dst).map(|_| ()).map_err(|e| io(e, dst));
    }
    let old = dst.with_extension("old");
    let _ = std::fs::remove_file(&old);
    if std::fs::copy(src, dst).is_ok() {
        return Ok(());
    }
    // Windows rejects in-place overwrite of a running `.exe`, but permits renaming it away first.
    if std::fs::rename(dst, &old).is_ok() {
        if let Err(e) = std::fs::copy(src, dst) {
            let _ = std::fs::rename(&old, dst);
            return Err(io(e, dst));
        }
        let _ = std::fs::remove_file(&old);
        return Ok(());
    }
    std::fs::copy(src, dst).map(|_| ()).map_err(|e| io(e, dst))
}

/// Copies `src` and sibling helper binaries (`luna-admin.exe`, `luna-launcher.exe`) into the
/// layout, creates the shortcut and the Apps entry. Requires COM on the calling thread.
pub fn install(src: &Path, layout: &Layout, version: &str) -> Result<PathBuf, CoreError> {
    std::fs::create_dir_all(&layout.dir).map_err(|e| io(e, &layout.dir))?;
    let _ = crate::autostart::stop_resident(Some(&layout.dir));
    let exe = layout.exe();
    if !layout.is_installed_exe(src) {
        copy_replacing_locked(src, &exe)?;
    }
    for helper in ["luna-admin.exe", "luna-launcher.exe"] {
        let sib = src.with_file_name(helper);
        let dst = layout.dir.join(helper);
        if sib.is_file() {
            if sib != dst {
                copy_replacing_locked(&sib, &dst)?;
            }
        } else if !dst.is_file() {
            return Err(CoreError::NotFound(sib.to_string_lossy().into_owned()));
        }
    }
    if let Some(dir) = layout.shortcut.parent() {
        std::fs::create_dir_all(dir).map_err(|e| io(e, dir))?;
    }
    create_shortcut(&exe, &layout.shortcut)?;
    let key = &layout.uninstall_key;
    let exe_s = exe.to_string_lossy();
    winreg::set_str(key, Some("DisplayName"), APP_NAME)?;
    winreg::set_str(key, Some("DisplayVersion"), version)?;
    winreg::set_str(key, Some("Publisher"), "Luna")?;
    winreg::set_str(key, Some("DisplayIcon"), &exe_s)?;
    winreg::set_str(key, Some("InstallLocation"), &layout.dir.to_string_lossy())?;
    winreg::set_str(
        key,
        Some("UninstallString"),
        &format!("\"{exe_s}\" {UNINSTALL_ARG}"),
    )?;
    winreg::set_dword(key, "NoModify", 1)?;
    winreg::set_dword(key, "NoRepair", 1)?;
    let bytes: u64 = crate::update::BINS
        .iter()
        .filter_map(|name| std::fs::metadata(layout.dir.join(name)).ok())
        .map(|m| m.len())
        .sum();
    let kb = bytes / 1024;
    winreg::set_dword(key, "EstimatedSize", u32::try_from(kb).unwrap_or(u32::MAX))?;
    Ok(exe)
}

/// Removes the shortcut, Apps entry, HKCU autostart (`run_key`), default-file-manager HKCU
/// registration (`classes`), optional `purge_data_dir`, and install folder (once exited).
pub fn uninstall_with(
    layout: &Layout,
    classes: &str,
    run_key: &str,
    purge_data_dir: Option<&Path>,
) -> Result<(), CoreError> {
    let _ = crate::autostart::stop_resident(Some(&layout.dir));
    crate::autostart::set_enabled(run_key, &layout.dir.join("luna-launcher.exe"), false)?;
    let exe_str = layout.dir.join("luna.exe").to_string_lossy().into_owned();
    crate::default_fm::disable(classes, Some(&exe_str))?;
    if layout.shortcut.exists() {
        std::fs::remove_file(&layout.shortcut).map_err(|e| io(e, &layout.shortcut))?;
    }
    if let Some(desk) = desktop_shortcut().filter(|p| p.exists()) {
        let _ = std::fs::remove_file(desk);
    }
    winreg::delete_tree(&layout.uninstall_key)?;
    if let Some(data) = purge_data_dir.filter(|p| p.exists()) {
        std::fs::remove_dir_all(data).map_err(|e| io(e, data))?;
    }
    let running_here = std::env::current_exe()
        .ok()
        .is_some_and(|cur| layout.is_installed_exe(&cur));
    if running_here || std::fs::remove_dir_all(&layout.dir).is_err() {
        remove_dir_later(&layout.dir);
    }
    Ok(())
}

/// Standard per-user uninstall (keeps `%LOCALAPPDATA%\Luna` settings).
pub fn uninstall(layout: &Layout, classes: &str) -> Result<(), CoreError> {
    uninstall_with(layout, classes, crate::autostart::RUN_KEY, None)
}

/// The running exe can't delete its own folder; a hidden `cmd` does it a moment later.
fn remove_dir_later(dir: &Path) {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let script = format!(
        "ping 127.0.0.1 -n 3 > nul & rmdir /s /q \"{}\"",
        dir.to_string_lossy()
    );
    // If this fails the folder simply stays; nothing else depends on it.
    let _ = std::process::Command::new("cmd.exe")
        .args(["/c", &script])
        .creation_flags(NO_WINDOW)
        .spawn();
}

fn create_shortcut(target: &Path, lnk: &Path) -> Result<(), CoreError> {
    let fail = |e: windows::core::Error| CoreError::Win32 {
        code: e.code().0 as u32,
        path: lnk.to_string_lossy().into_owned(),
    };
    let wtarget = to_wide_z(&target.to_string_lossy());
    let wdir = to_wide_z(
        &target
            .parent()
            .map_or(String::new(), |d| d.to_string_lossy().into_owned()),
    );
    let wlnk = to_wide_z(&lnk.to_string_lossy());
    // SAFETY: In-proc shell link on a COM thread; strings are NUL-terminated locals.
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(fail)?;
        link.SetPath(PCWSTR(wtarget.as_ptr())).map_err(fail)?;
        link.SetWorkingDirectory(PCWSTR(wdir.as_ptr()))
            .map_err(fail)?;
        link.SetIconLocation(PCWSTR(wtarget.as_ptr()), 0)
            .map_err(fail)?;
        let file: IPersistFile = link.cast().map_err(fail)?;
        file.Save(PCWSTR(wlnk.as_ptr()), true).map_err(fail)
    }
}

/// Resolves the user's Desktop `.lnk` path for Luna Explorer (respects OneDrive redirection).
pub fn desktop_shortcut() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    // SAFETY: Standard Shell API; freed with `CoTaskMemFree`.
    let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: `SHGetKnownFolderPath` returns a NUL-terminated UTF-16 path.
    let dir = unsafe { raw.to_string() }.ok();
    // SAFETY: Owned pointer from `SHGetKnownFolderPath`.
    unsafe { CoTaskMemFree(Some(raw.0 as *const _)) };
    dir.map(|d| PathBuf::from(d).join(format!("{APP_NAME}.lnk")))
}

/// Creates a `.lnk` shortcut to `target` at `lnk` (parent directory is created if needed).
pub fn ensure_shortcut(target: &Path, lnk: &Path) -> Result<(), CoreError> {
    if let Some(dir) = lnk.parent() {
        std::fs::create_dir_all(dir).map_err(|e| io(e, dir))?;
    }
    create_shortcut(target, lnk)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_fake_bundle(dir: &Path, suffix: &[u8]) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let exe = dir.join("luna.exe");
        std::fs::write(&exe, [b"MZ fake exe ", suffix].concat()).unwrap();
        std::fs::write(
            dir.join("luna-admin.exe"),
            [b"MZ fake admin ", suffix].concat(),
        )
        .unwrap();
        std::fs::write(
            dir.join("luna-launcher.exe"),
            [b"MZ fake launcher ", suffix].concat(),
        )
        .unwrap();
        exe
    }

    #[test]
    fn installs_and_uninstalls_into_a_test_layout() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        // SAFETY: Test thread initializes its own STA.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let tmp = tempfile::tempdir().unwrap();
        let src = write_fake_bundle(&tmp.path().join("build"), b"v1");
        let layout = Layout {
            dir: tmp.path().join("Programs").join("Luna"),
            shortcut: tmp.path().join("Start").join("Luna Explorer.lnk"),
            uninstall_key: r"Software\LunaTest\install\Uninstall".to_owned(),
        };
        let run_key = r"Software\LunaTest\install\Run";
        let classes_key = r"Software\LunaTest\install\Classes";
        let data_dir = tmp.path().join("LocalData").join("Luna");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(data_dir.join("settings.ini"), "density=compact\n").unwrap();

        winreg::delete_tree(r"Software\LunaTest\install").unwrap();
        assert!(!layout.is_installed());
        let exe = install(&src, &layout, "1.2.3").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ fake exe v1");
        assert!(layout.dir.join("luna-admin.exe").is_file());
        assert!(layout.dir.join("luna-launcher.exe").is_file());
        assert!(layout.shortcut.exists());
        assert!(layout.is_installed());
        assert!(layout.is_installed_exe(&exe) && !layout.is_installed_exe(&src));
        let un = winreg::get_str(&layout.uninstall_key, Some("UninstallString")).unwrap();
        assert!(un.ends_with("--uninstall") && un.contains("luna.exe"));
        // Simulate autostart enabled under test Run key before uninstalling.
        crate::autostart::set_enabled(run_key, &layout.dir.join("luna-launcher.exe"), true)
            .unwrap();
        assert!(crate::autostart::is_enabled(
            run_key,
            &layout.dir.join("luna-launcher.exe")
        ));
        // Reinstalling from the installed copy must not try to copy onto itself.
        install(&exe, &layout, "1.2.4").unwrap();
        // Default uninstall keeps user settings in `data_dir` when purge is `None`.
        uninstall_with(&layout, classes_key, run_key, None).unwrap();
        assert!(!layout.shortcut.exists() && !layout.is_installed());
        assert!(!crate::autostart::is_enabled(
            run_key,
            &layout.dir.join("luna-launcher.exe")
        ));
        assert!(data_dir.join("settings.ini").is_file());
        assert!(!layout.dir.exists());

        // Optional purge deletes user settings dir when explicitly requested.
        let exe2 = install(&src, &layout, "1.2.5").unwrap();
        assert!(exe2.is_file());
        uninstall_with(&layout, classes_key, run_key, Some(&data_dir)).unwrap();
        assert!(!data_dir.exists());
        winreg::delete_tree(r"Software\LunaTest\install").unwrap();
        winreg::prune_empty_test_root();
    }

    #[test]
    fn install_errors_when_helper_binary_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("lone").join("luna.exe");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::write(&src, b"MZ lone").unwrap();
        let layout = Layout {
            dir: tmp.path().join("Programs").join("Luna"),
            shortcut: tmp.path().join("Start").join("Luna Explorer.lnk"),
            uninstall_key: r"Software\LunaTest\install_missing\Uninstall".to_owned(),
        };
        assert!(matches!(
            install(&src, &layout, "1.2.3"),
            Err(CoreError::NotFound(_))
        ));
    }
}
