use crate::error::AppError;
use crate::model::{DriveInfo, DriveKind};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::Win32::System::WindowsProgramming::{
    DRIVE_CDROM, DRIVE_FIXED, DRIVE_REMOTE, DRIVE_REMOVABLE,
};

fn kind_from_drive_type(drive_type: u32) -> DriveKind {
    match drive_type {
        DRIVE_FIXED => DriveKind::Fixed,
        DRIVE_REMOVABLE => DriveKind::Removable,
        DRIVE_REMOTE => DriveKind::Network,
        DRIVE_CDROM => DriveKind::Cdrom,
        _ => DriveKind::Unknown,
    }
}

fn decode_wide_z(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn read_volume_info(wide_root: &[u16]) -> (String, String) {
    let mut vol_name = [0u16; 261];
    let mut fs_name = [0u16; 261];
    // SAFETY: `wide_root` is NUL-terminated UTF-16 and output buffers are valid writable slices.
    let ok = unsafe {
        GetVolumeInformationW(
            PCWSTR(wide_root.as_ptr()),
            Some(&mut vol_name),
            None,
            None,
            None,
            Some(&mut fs_name),
        )
    };
    if ok.is_ok() {
        (decode_wide_z(&vol_name), decode_wide_z(&fs_name))
    } else {
        (String::new(), String::new())
    }
}

fn read_disk_space(wide_root: &[u16]) -> (u64, u64) {
    let mut free_avail = 0u64;
    let mut total_bytes = 0u64;
    // SAFETY: `wide_root` is NUL-terminated UTF-16 and pointers reference initialized stack `u64`s.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide_root.as_ptr()),
            Some(&raw mut free_avail),
            Some(&raw mut total_bytes),
            None,
        )
    };
    if ok.is_ok() {
        (total_bytes, free_avail)
    } else {
        (0, 0)
    }
}

/// Synchronously queries logical drives and their capacity/filesystem metadata.
pub fn list_drives_sync() -> Result<Vec<DriveInfo>, AppError> {
    // SAFETY: `GetLogicalDrives` takes no arguments and returns a bitmask of drive letters.
    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();
    for bit in 0..26u8 {
        if (mask & (1u32 << bit)) == 0 {
            continue;
        }
        let letter_char = (b'A' + bit) as char;
        let letter = format!("{letter_char}:");
        let root = format!("{letter}\\");
        let wide_root: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide_root` is a valid NUL-terminated drive root path like `C:\`.
        let kind = kind_from_drive_type(unsafe { GetDriveTypeW(PCWSTR(wide_root.as_ptr())) });
        let (label, fs_type) = read_volume_info(&wide_root);
        let (total, free) = read_disk_space(&wide_root);
        drives.push(DriveInfo {
            letter,
            label,
            fs_type,
            total,
            free,
            kind,
        });
    }
    Ok(drives)
}

/// Extracts uppercase drive letters whose filesystem is `NTFS`.
pub fn filter_ntfs_drives(drives: &[DriveInfo]) -> Vec<char> {
    drives
        .iter()
        .filter(|d| d.fs_type.eq_ignore_ascii_case("NTFS"))
        .filter_map(|d| d.letter.chars().next())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Returns uppercase drive letters for all mounted NTFS volumes.
pub fn list_ntfs_drives_sync() -> Vec<char> {
    list_drives_sync()
        .map(|drives| filter_ntfs_drives(&drives))
        .unwrap_or_default()
}

/// Lists all mounted logical drives off the main thread.
pub async fn list_drives() -> Result<Vec<DriveInfo>, AppError> {
    tokio::task::spawn_blocking(list_drives_sync)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_drive_type_constants_to_drive_kind() {
        assert_eq!(kind_from_drive_type(DRIVE_FIXED), DriveKind::Fixed);
        assert_eq!(kind_from_drive_type(DRIVE_REMOVABLE), DriveKind::Removable);
        assert_eq!(kind_from_drive_type(DRIVE_REMOTE), DriveKind::Network);
        assert_eq!(kind_from_drive_type(DRIVE_CDROM), DriveKind::Cdrom);
        assert_eq!(kind_from_drive_type(999), DriveKind::Unknown);
    }

    #[test]
    fn lists_at_least_one_mounted_drive_on_windows() {
        let drives = list_drives_sync().expect("list drives");
        assert!(!drives.is_empty());
        assert!(drives.iter().any(|d| d.letter.ends_with(':')));
    }

    #[test]
    fn filters_only_ntfs_drive_letters() {
        let sample = vec![
            DriveInfo {
                letter: "c:".into(),
                label: "OS".into(),
                fs_type: "NTFS".into(),
                total: 1,
                free: 1,
                kind: DriveKind::Fixed,
            },
            DriveInfo {
                letter: "E:".into(),
                label: "USB".into(),
                fs_type: "FAT32".into(),
                total: 1,
                free: 1,
                kind: DriveKind::Removable,
            },
            DriveInfo {
                letter: "D:".into(),
                label: "Data".into(),
                fs_type: "ntfs".into(),
                total: 1,
                free: 1,
                kind: DriveKind::Fixed,
            },
        ];
        assert_eq!(filter_ntfs_drives(&sample), vec!['C', 'D']);
    }
}
