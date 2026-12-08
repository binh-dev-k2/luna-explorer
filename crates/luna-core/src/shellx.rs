//! Small shell commands: Open with, Share and Set as desktop background.

use crate::path::to_wide_z;
use crate::CoreError;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, IShellItem, SHOpenWithDialog,
    FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OAIF_REGISTER_EXT, OPENASINFO, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER,
};

fn win(e: &windows::core::Error, what: &str) -> CoreError {
    CoreError::Win32 {
        code: e.code().0 as u32,
        path: what.to_owned(),
    }
}

/// Windows' "Open with" chooser for one file (it opens the file with the pick).
pub fn open_with(owner: HWND, path: &str) -> Result<(), CoreError> {
    let wide = to_wide_z(path);
    let info = OPENASINFO {
        pcszFile: PCWSTR(wide.as_ptr()),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_EXEC,
    };
    // SAFETY: Modal shell dialog; `wide` outlives the call.
    unsafe { SHOpenWithDialog(Some(owner), &raw const info) }.map_err(|e| win(&e, path))
}

/// Windows' share sheet for items in `dir` (the shell's "Share" verb).
pub fn share(owner: HWND, dir: &str, names: &[String]) -> Result<(), CoreError> {
    crate::shellmenu::invoke_verb(owner, dir, names, "Windows.ModernShare")
}

/// Checks if Windows shell exposes `"pintostartscreen"` for `names` in `dir`.
pub fn can_pin_to_start(owner: HWND, dir: &str, names: &[String]) -> bool {
    crate::shellmenu::has_verb(owner, dir, names, "pintostartscreen")
}

/// Pins `names` in `dir` to Windows Start (`"pintostartscreen"` shell verb).
pub fn pin_to_start(owner: HWND, dir: &str, names: &[String]) -> Result<(), CoreError> {
    crate::shellmenu::invoke_verb(owner, dir, names, "pintostartscreen")
}

/// Image extensions Windows can use as wallpaper.
pub fn is_wallpaper_ext(ext: &str) -> bool {
    matches!(
        ext,
        "jpg" | "jpeg" | "png" | "bmp" | "gif" | "tif" | "tiff" | "jfif" | "webp"
    )
}

/// Makes `path` the desktop background (saved for the user and broadcast).
pub fn set_wallpaper(path: &str) -> Result<(), CoreError> {
    let mut wide = to_wide_z(path);
    // SAFETY: SPI_SETDESKWALLPAPER reads a NUL-terminated path from our buffer.
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_mut_ptr().cast()),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
    .map_err(|e| win(&e, path))
}

/// Native Windows folder picker (`IFileOpenDialog` + `FOS_PICKFOLDERS`). Returns `None` on cancel.
pub fn pick_folder(owner: HWND) -> Option<String> {
    // SAFETY: Standard modal COM FileOpenDialog invoked on the UI STA thread.
    unsafe {
        let dlg: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
            .ok()?;
        dlg.Show(Some(owner)).ok()?;
        let item: IShellItem = dlg.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const std::ffi::c_void));
        path
    }
}

/// Native Windows Save As dialog for exporting `.csv` or `.txt` files. Returns `None` on cancel.
pub fn save_export_dialog(owner: HWND, default_name: &str) -> Option<String> {
    let csv_lbl = to_wide_z("CSV (*.csv)");
    let csv_pat = to_wide_z("*.csv");
    let txt_lbl = to_wide_z("Text (*.txt)");
    let txt_pat = to_wide_z("*.txt");
    let name_w = to_wide_z(default_name);
    let def_ext = to_wide_z("csv");
    let specs = [
        COMDLG_FILTERSPEC {
            pszName: PCWSTR(csv_lbl.as_ptr()),
            pszSpec: PCWSTR(csv_pat.as_ptr()),
        },
        COMDLG_FILTERSPEC {
            pszName: PCWSTR(txt_lbl.as_ptr()),
            pszSpec: PCWSTR(txt_pat.as_ptr()),
        },
    ];
    // SAFETY: Standard modal COM FileSaveDialog on the UI STA thread; wide buffers outlive `Show`.
    unsafe {
        let dlg: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_OVERWRITEPROMPT)
            .ok()?;
        dlg.SetFileTypes(&specs).ok()?;
        dlg.SetDefaultExtension(PCWSTR(def_ext.as_ptr())).ok()?;
        dlg.SetFileName(PCWSTR(name_w.as_ptr())).ok()?;
        dlg.Show(Some(owner)).ok()?;
        let item: IShellItem = dlg.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const std::ffi::c_void));
        path
    }
}

#[cfg(test)]
mod tests {
    use super::is_wallpaper_ext;

    #[test]
    fn wallpaper_types() {
        assert!(is_wallpaper_ext("jpg") && is_wallpaper_ext("png"));
        assert!(!is_wallpaper_ext("txt") && !is_wallpaper_ext(""));
    }
}
