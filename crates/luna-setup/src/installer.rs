//! Installation payload staging, folder picker, UAC elevation fallback, and registration.

use std::path::{Path, PathBuf};

use luna_core::elevate::is_access_denied;
use luna_core::install::{self, Layout, UNINSTALL_KEY};
use luna_core::path::to_wide_z;
use luna_core::{archive, autostart, default_fm, CoreError};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, ShellExecuteExW,
    FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

include!(concat!(env!("OUT_DIR"), "/payload.rs"));

#[derive(Clone, Debug)]
pub struct InstallOpts {
    pub dir: PathBuf,
    pub desktop_shortcut: bool,
    pub autostart: bool,
    pub default_fm: bool,
    pub launch_after: bool,
}

impl InstallOpts {
    pub fn default_user() -> Option<Self> {
        let layout = Layout::user()?;
        Some(Self {
            dir: layout.dir,
            desktop_shortcut: true,
            autostart: true,
            default_fm: false,
            launch_after: true,
        })
    }
}

struct ComGuard(bool);
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Matches a successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn ensure_com() -> ComGuard {
    // SAFETY: Standard STA initialization for Shell dialogs and `ShellExecuteExW`.
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    ComGuard(hr.is_ok())
}

/// Keeps custom folders named `Luna` or empty folders intact, while appending `Luna`
/// when the user picks a drive root (`C:\`) or an existing populated folder (`Program Files`).
pub fn normalize_install_dir(picked: &Path) -> PathBuf {
    let is_luna = picked
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("Luna"));
    if is_luna {
        return picked.to_path_buf();
    }
    let non_empty = picked.parent().is_none()
        || std::fs::read_dir(picked).is_ok_and(|mut it| it.next().is_some());
    if non_empty {
        picked.join("Luna")
    } else {
        picked.to_path_buf()
    }
}

/// Opens the native Windows folder picker so the user can choose where Luna is installed.
pub fn pick_install_folder(owner: HWND, current: &Path) -> Option<PathBuf> {
    let _com = ensure_com();
    // SAFETY: Standard `IFileOpenDialog` modal folder picker owned by `owner`.
    unsafe {
        let dlg: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
            .ok()?;
        dlg.SetTitle(w!("Chọn thư mục cài đặt Luna Explorer"))
            .ok()?;
        let seed = if current.is_dir() {
            Some(current)
        } else {
            current.parent().filter(|p| p.is_dir())
        };
        if let Some(dir) = seed {
            let wdir = to_wide_z(&dir.to_string_lossy());
            if let Ok(item) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wdir.as_ptr()), None)
            {
                let _ = dlg.SetFolder(&item);
            }
        }
        dlg.Show(Some(owner)).ok()?;
        let item = dlg.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = raw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(raw.0 as *const _));
        path.map(|p| normalize_install_dir(&p))
    }
}

/// Resolves `luna.exe` from the embedded release ZIP or sibling release files next to `setup_exe`.
pub fn stage_payload(setup_exe: &Path, stage_dir: &Path) -> Result<PathBuf, CoreError> {
    if !EMBEDDED_ZIP.is_empty() {
        std::fs::create_dir_all(stage_dir).map_err(|e| io_err(e, stage_dir))?;
        let zip_path = stage_dir.join("luna-payload.zip");
        std::fs::write(&zip_path, EMBEDDED_ZIP).map_err(|e| io_err(e, &zip_path))?;
        return extract_stage(&zip_path, stage_dir);
    }

    let exe_dir = setup_exe
        .parent()
        .ok_or_else(|| CoreError::NotFound("setup directory".into()))?;
    if exe_dir.join("luna.exe").is_file() {
        return Ok(exe_dir.join("luna.exe"));
    }
    let versioned = exe_dir.join(format!("luna-{}.zip", env!("CARGO_PKG_VERSION")));
    let zip = if versioned.is_file() {
        Some(versioned)
    } else {
        find_zip_in(exe_dir)
    };
    match zip {
        Some(path) => {
            std::fs::create_dir_all(stage_dir).map_err(|e| io_err(e, stage_dir))?;
            extract_stage(&path, stage_dir)
        }
        None => Err(CoreError::NotFound(
            "Không tìm thấy gói cài đặt Luna (luna.exe hoặc luna-*.zip)".into(),
        )),
    }
}

fn find_zip_in(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("luna-") && n.ends_with(".zip"))
        })
}

fn extract_stage(zip_path: &Path, stage_dir: &Path) -> Result<PathBuf, CoreError> {
    archive::extract_into(zip_path, stage_dir)?;
    let exe = stage_dir.join("luna.exe");
    if exe.is_file() {
        Ok(exe)
    } else {
        Err(CoreError::NotFound(exe.to_string_lossy().into_owned()))
    }
}

fn io_err(e: std::io::Error, path: &Path) -> CoreError {
    CoreError::from_win32(
        e.raw_os_error().unwrap_or(0) as u32,
        &path.to_string_lossy(),
    )
}

pub fn run_install(
    setup_exe: &Path,
    opts: &InstallOpts,
    layout: &Layout,
    classes: &str,
    run_key: &str,
    desktop_lnk: Option<&Path>,
) -> Result<PathBuf, CoreError> {
    let _com = ensure_com();
    let stage = std::env::temp_dir().join(format!("luna-setup-{}", std::process::id()));
    let result = (|| -> Result<PathBuf, CoreError> {
        let src_exe = stage_payload(setup_exe, &stage)?;
        let installed = install::install(&src_exe, layout, env!("CARGO_PKG_VERSION"))?;
        if opts.desktop_shortcut {
            if let Some(lnk) = desktop_lnk {
                install::ensure_shortcut(&installed, lnk)?;
            }
        }
        let launcher = layout.dir.join("luna-launcher.exe");
        if opts.autostart && launcher.is_file() {
            autostart::set_enabled(run_key, &launcher, true)?;
            if layout.uninstall_key == UNINSTALL_KEY {
                let _ = autostart::start_resident(&launcher);
            }
        }
        if opts.default_fm {
            default_fm::enable(classes, &installed.to_string_lossy())?;
        }
        Ok(installed)
    })();
    let _ = std::fs::remove_dir_all(&stage);
    result
}

/// Re-launches `setup_exe` with UAC `"runas"` when installing into a protected directory.
/// Always passes `--no-launch` so the non-elevated UI launches Luna at normal privileges afterwards.
pub fn run_elevated_setup(
    owner: HWND,
    setup_exe: &Path,
    opts: &InstallOpts,
) -> Result<bool, String> {
    let _com = ensure_com();
    let mut args = format!(
        "--silent --elevated --no-launch \"--dir={}\"",
        opts.dir.to_string_lossy()
    );
    if !opts.desktop_shortcut {
        args.push_str(" --no-desktop");
    }
    if !opts.autostart {
        args.push_str(" --no-autostart");
    }
    if opts.default_fm {
        args.push_str(" --default-fm");
    }
    let file_w = to_wide_z(&setup_exe.to_string_lossy());
    let param_w = to_wide_z(&args);
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: owner,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: PCWSTR(param_w.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `file_w`, `param_w`, and `sei` remain valid across synchronous `ShellExecuteExW`.
    if let Err(e) = unsafe { ShellExecuteExW(&raw mut sei) } {
        // SAFETY: Reads last Win32 error immediately after `ShellExecuteExW` failure.
        let code = unsafe { GetLastError() };
        if code == ERROR_CANCELLED || e.code().0 as u32 == 0x8007_04C7 {
            return Ok(false);
        }
        return Err(e.to_string());
    }
    if sei.hProcess.is_invalid() {
        return Ok(false);
    }
    let mut exit_code = 1u32;
    // SAFETY: Owned handle returned by `ShellExecuteExW`; closed immediately after wait.
    unsafe {
        let _ = WaitForSingleObject(sei.hProcess, INFINITE);
        let _ = GetExitCodeProcess(sei.hProcess, &raw mut exit_code);
        let _ = CloseHandle(sei.hProcess);
    }
    if exit_code == 0 {
        Ok(true)
    } else {
        Err("Cài đặt với quyền Quản trị viên thất bại.".to_owned())
    }
}

pub fn needs_elevation(err: &CoreError) -> bool {
    is_access_denied(err)
}

pub fn perform_user_install(owner: HWND, opts: &InstallOpts) -> Result<PathBuf, String> {
    let setup_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut layout = Layout::user().ok_or_else(|| "Thiếu LOCALAPPDATA/APPDATA".to_owned())?;
    layout.dir = opts.dir.clone();
    let desk = install::desktop_shortcut();
    match run_install(
        &setup_exe,
        opts,
        &layout,
        r"Software\Classes",
        luna_core::autostart::RUN_KEY,
        desk.as_deref(),
    ) {
        Ok(exe) => Ok(exe),
        Err(err) if needs_elevation(&err) => {
            if run_elevated_setup(owner, &setup_exe, opts)? {
                Ok(layout.exe())
            } else {
                Err("Đã hủy cấp quyền Quản trị viên.".to_owned())
            }
        }
        Err(err) => Err(err.to_string()),
    }
}

pub fn launch_installed(exe: &Path) {
    let _ = std::process::Command::new(exe).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_fake_bundle(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        for name in ["luna.exe", "luna-admin.exe", "luna-launcher.exe"] {
            std::fs::write(dir.join(name), format!("MZ {name}")).unwrap();
        }
    }

    #[test]
    fn normalize_dir_appends_luna_for_roots_and_non_empty_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let populated = tmp.path().join("Programs");
        std::fs::create_dir_all(&populated).unwrap();
        std::fs::write(populated.join("other.txt"), b"x").unwrap();
        assert_eq!(normalize_install_dir(&populated), populated.join("Luna"));

        let empty = tmp.path().join("MyApps");
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(normalize_install_dir(&empty), empty);

        let named_luna = populated.join("Luna");
        assert_eq!(normalize_install_dir(&named_luna), named_luna);
        assert_eq!(
            normalize_install_dir(Path::new(r"C:\")),
            PathBuf::from(r"C:\Luna")
        );
    }

    #[test]
    fn installs_from_sibling_bundle_with_shortcuts_and_cleans_up() {
        let tmp = tempfile::tempdir().unwrap();
        let src_dir = tmp.path().join("src");
        write_fake_bundle(&src_dir);
        let setup_exe = src_dir.join("LunaSetup.exe");
        std::fs::write(&setup_exe, b"MZ setup").unwrap();

        let install_dir = tmp.path().join("Apps").join("Luna");
        let start_lnk = tmp.path().join("Start").join("Luna Explorer.lnk");
        let desk_lnk = tmp.path().join("Desktop").join("Luna Explorer.lnk");
        let prefix = format!(r"Software\LunaTest\Setup_{}", std::process::id());
        let layout = Layout {
            dir: install_dir.clone(),
            shortcut: start_lnk.clone(),
            uninstall_key: format!(r"{prefix}\Uninstall"),
        };
        let opts = InstallOpts {
            dir: install_dir.clone(),
            desktop_shortcut: true,
            autostart: true,
            default_fm: true,
            launch_after: false,
        };

        let classes = format!(r"{prefix}\Classes");
        let run_key = format!(r"{prefix}\Run");
        let exe = run_install(
            &setup_exe,
            &opts,
            &layout,
            &classes,
            &run_key,
            Some(&desk_lnk),
        )
        .expect("setup install");
        assert!(exe.is_file());
        assert!(install_dir.join("luna-admin.exe").is_file());
        assert!(install_dir.join("luna-launcher.exe").is_file());
        assert!(start_lnk.is_file());
        assert!(desk_lnk.is_file());
        assert!(layout.is_installed());
        assert!(autostart::is_enabled(
            &run_key,
            &install_dir.join("luna-launcher.exe")
        ));

        install::uninstall_with(&layout, &classes, &run_key, None).unwrap();
        let _ = std::fs::remove_file(&desk_lnk);
        let _ = luna_core::winreg::delete_tree(&prefix);
    }
}
