//! Read-only ZIP virtual filesystem view and write-action guards.

use super::App;
use crate::i18n::ts;
use luna_core::path;
use luna_core::zip_vfs::split_zip_path;
use windows::core::{w, PCWSTR};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

impl App {
    /// Returns `true` when the active tab is browsing inside a `.zip` archive.
    pub(super) fn is_zip_view(&self) -> bool {
        split_zip_path(&self.model.path).is_some()
    }

    /// Blocks mutating operations while browsing a read-only ZIP view, flashing a notice.
    pub(super) fn guard_zip_writable(&mut self) -> bool {
        if !self.is_zip_view() {
            return false;
        }
        self.flash = Some(ts("ZIP archive is read-only").to_owned());
        self.dirty_status = true;
        self.dirty_chrome = true;
        true
    }

    /// Opens a folder or enters a `.zip` archive virtually; regular files launch via ShellExecute.
    pub(super) fn open_zip_or_file(&mut self, is_dir: bool, ext: &str, full: String) {
        if self.is_zip_view() {
            if is_dir {
                self.navigate(full, true);
            } else {
                self.flash = Some(ts("Read-only ZIP archive (extract to open files)").to_owned());
                self.dirty_status = true;
                self.dirty_chrome = true;
            }
            return;
        }
        if is_dir || (crate::display::opts().browse_zip && ext.eq_ignore_ascii_case("zip")) {
            self.navigate(full, true);
            return;
        }
        let wide = path::to_wide_z(&full);
        // SAFETY: `wide` is NUL-terminated; ShellExecute launches the default handler for the file.
        unsafe {
            ShellExecuteW(
                Some(self.hwnd),
                w!("open"),
                PCWSTR(wide.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
    }
}

#[cfg(test)]
mod tests {
    use luna_core::zip_vfs::split_zip_path;

    #[test]
    fn split_zip_ignores_regular_folders() {
        let dir = std::env::temp_dir();
        assert_eq!(split_zip_path(&dir.to_string_lossy()), None);
    }
}
