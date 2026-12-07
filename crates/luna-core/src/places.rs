//! Drives and well-known user folders for the sidebar.
//!
//! Network and optical drives are reported without volume details: querying them can block for
//! seconds (disconnected share, spinning disc), and the sidebar must never stall startup.

use std::ffi::c_void;

use crate::path::to_wide_z;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    Optical,
    Other,
}

impl DriveKind {
    fn from_type(t: u32) -> Self {
        match t {
            DRIVE_FIXED => Self::Fixed,
            DRIVE_REMOVABLE => Self::Removable,
            DRIVE_REMOTE => Self::Network,
            DRIVE_CDROM => Self::Optical,
            _ => Self::Other,
        }
    }

    /// Whether volume label and free space can be queried without risking a long block.
    fn is_safe_to_query(self) -> bool {
        matches!(self, Self::Fixed | Self::Removable)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    /// Root path, e.g. `C:\`.
    pub root: String,
    pub label: String,
    pub kind: DriveKind,
    pub total: u64,
    pub free: u64,
}

impl Drive {
    /// Display name like "OS (C:)" or "Local Disk (D:)".
    pub fn title(&self) -> String {
        let letter = self.root.trim_end_matches('\\');
        let name = if self.label.is_empty() {
            default_label(self.kind)
        } else {
            &self.label
        };
        format!("{name} ({letter})")
    }

    /// Used fraction 0..=1, or `None` when unknown.
    pub fn used_fraction(&self) -> Option<f32> {
        (self.total > 0).then(|| (self.total.saturating_sub(self.free)) as f32 / self.total as f32)
    }
}

fn default_label(kind: DriveKind) -> &'static str {
    match kind {
        DriveKind::Fixed => "Local Disk",
        DriveKind::Removable => "USB Drive",
        DriveKind::Network => "Network Drive",
        DriveKind::Optical => "DVD Drive",
        DriveKind::Other => "Drive",
    }
}

/// All logical drives, A..Z order.
pub fn drives() -> Vec<Drive> {
    drive_roots().into_iter().map(drive_info).collect()
}

/// Root paths (`C:\`, …) of present drive letters, without touching the volumes.
pub fn drive_roots() -> Vec<String> {
    // SAFETY: No arguments; returns a bitmask of present drive letters.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .collect()
}

fn drive_info(root: String) -> Drive {
    let wide = to_wide_z(&root);
    // SAFETY: `wide` is a NUL-terminated root path.
    let kind = DriveKind::from_type(unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) });
    let mut drive = Drive {
        root,
        label: String::new(),
        kind,
        total: 0,
        free: 0,
    };
    if !kind.is_safe_to_query() {
        return drive;
    }
    let mut name = [0u16; 261];
    // SAFETY: `name` is a writable buffer; other outputs are not requested.
    if unsafe {
        GetVolumeInformationW(
            PCWSTR(wide.as_ptr()),
            Some(&mut name),
            None,
            None,
            None,
            None,
        )
    }
    .is_ok()
    {
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        drive.label = String::from_utf16_lossy(&name[..len]);
    }
    let (mut avail, mut total) = (0u64, 0u64);
    // SAFETY: Out-pointers reference locals.
    if unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&raw mut avail),
            Some(&raw mut total),
            None,
        )
    }
    .is_ok()
    {
        drive.total = total;
        drive.free = avail;
    }
    drive
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Desktop,
    Downloads,
    Documents,
    Pictures,
    Music,
    Videos,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub kind: PlaceKind,
    pub label: &'static str,
    pub path: String,
}

/// Quick-access folders that exist for the current user.
pub fn known_folders() -> Vec<Place> {
    let list: [(PlaceKind, &str, GUID); 6] = [
        (PlaceKind::Desktop, "Desktop", FOLDERID_Desktop),
        (PlaceKind::Downloads, "Downloads", FOLDERID_Downloads),
        (PlaceKind::Documents, "Documents", FOLDERID_Documents),
        (PlaceKind::Pictures, "Pictures", FOLDERID_Pictures),
        (PlaceKind::Music, "Music", FOLDERID_Music),
        (PlaceKind::Videos, "Videos", FOLDERID_Videos),
    ];
    list.into_iter()
        .filter_map(|(kind, label, id)| {
            known_folder_path(&id).map(|path| Place { kind, label, path })
        })
        .collect()
}

fn known_folder_path(id: &GUID) -> Option<String> {
    // SAFETY: `id` is a valid KNOWNFOLDERID; the returned buffer is freed with CoTaskMemFree.
    let raw = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: `raw` is a NUL-terminated string allocated by the shell.
    let path = unsafe { raw.to_string() }.ok();
    // SAFETY: Freeing the shell allocation exactly once.
    unsafe { CoTaskMemFree(Some(raw.0 as *const c_void)) };
    path.filter(|p| std::path::Path::new(p).is_dir())
}

/// `true` when `wsl.exe` exists on Windows (System32 or `PATH`) without spawning WSL.
pub fn which_wsl() -> bool {
    if let Some(root) = std::env::var_os("SystemRoot") {
        let p = std::path::PathBuf::from(root)
            .join("System32")
            .join("wsl.exe");
        if p.is_file() {
            return true;
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if dir.join("wsl.exe").is_file() {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{drives, known_folders, Drive, DriveKind};

    #[test]
    fn titles_and_usage() {
        let d = Drive {
            root: r"C:\".into(),
            label: "OS".into(),
            kind: DriveKind::Fixed,
            total: 200,
            free: 50,
        };
        assert_eq!(d.title(), "OS (C:)");
        assert_eq!(d.used_fraction(), Some(0.75));
        let n = Drive {
            root: r"Z:\".into(),
            label: String::new(),
            kind: DriveKind::Network,
            total: 0,
            free: 0,
        };
        assert_eq!(n.title(), "Network Drive (Z:)");
        assert_eq!(n.used_fraction(), None);
    }

    #[test]
    fn system_drive_and_profile_folders_are_found() {
        let all = drives();
        let c = all.iter().find(|d| d.root == r"C:\").expect("C: drive");
        assert_eq!(c.kind, DriveKind::Fixed);
        assert!(c.total > 0 && c.free <= c.total);
        assert!(!known_folders().is_empty());
    }
}
