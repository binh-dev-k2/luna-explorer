//! Detailed drive metadata, BitLocker state, safe Format (`SHFormatDrive`), AutoPlay, and Unlock helpers.

use std::path::Path;

use crate::path::to_wide_z;
use crate::places::DriveKind;
use crate::CoreError;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, HWND, PROPERTYKEY};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDiskFreeSpaceW, GetDriveTypeW, GetVolumeInformationW,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, PSGetPropertyKeyFromName, SHGetPropertyStoreFromParsingName, GPS_DEFAULT,
};
use windows::Win32::UI::Shell::{
    SHFormatDrive, ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHFMT_ID_DEFAULT,
    SHFMT_OPT,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// `FVE_E_LOCKED_VOLUME` (`0x80310000`).
const FVE_E_LOCKED_VOLUME: u32 = 0x8031_0000;
const ERROR_LOCKED_VOL_NTFS: u32 = 0x8007_1770; // 6000 wrapped

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitLockerState {
    Disabled,
    Enabled,
    Locked,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveDetails {
    pub root: String,
    pub label: String,
    pub kind: DriveKind,
    pub filesystem: String,
    pub total: u64,
    pub free: u64,
    pub cluster_size: u32,
    pub serial: u32,
    pub bitlocker: BitLockerState,
    pub is_system: bool,
}

impl DriveDetails {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }

    pub fn used_fraction(&self) -> Option<f32> {
        (self.total > 0).then(|| self.used() as f32 / self.total as f32)
    }

    pub fn serial_formatted(&self) -> String {
        if self.serial == 0 {
            String::new()
        } else {
            format!("{:04X}-{:04X}", self.serial >> 16, self.serial & 0xFFFF)
        }
    }
}

/// Converts a raw root like `"C:\\"` or `"d:"` into 0..25 drive index for `SHFormatDrive`.
pub fn drive_index(root: &str) -> Option<u32> {
    let b = root.trim().as_bytes().first().copied()?;
    let ch = b.to_ascii_uppercase();
    (ch.is_ascii_uppercase() && root.trim().as_bytes().get(1) == Some(&b':'))
        .then(|| u32::from(ch - b'A'))
}

/// Blocks formatting the OS / boot / pagefile drive (`C:` or `%SystemDrive%` or `%SystemRoot%`).
pub fn is_system_drive(root: &str) -> bool {
    let Some(idx) = drive_index(root) else {
        return false;
    };
    let letter = (b'A' + idx as u8) as char;
    if letter == 'C' {
        return true;
    }
    for var in ["SystemDrive", "SystemRoot"] {
        if let Some(val) = std::env::var_os(var) {
            if let Some(v_idx) = drive_index(&val.to_string_lossy()) {
                if v_idx == idx {
                    return true;
                }
            }
        }
    }
    let prefix = format!("{letter}:\\");
    ["pagefile.sys", "swapfile.sys", "hiberfil.sys"]
        .iter()
        .any(|f| Path::new(&format!("{prefix}{f}")).exists())
}

/// Maps `System.Volume.BitLockerProtection` integer code to [`BitLockerState`].
pub fn bitlocker_from_code(code: i32) -> BitLockerState {
    match code {
        0 => BitLockerState::Disabled,
        1..=5 | 7 | 8 => BitLockerState::Enabled,
        6 => BitLockerState::Locked,
        _ => BitLockerState::Unknown,
    }
}

pub fn query_drive_details(root: &str) -> DriveDetails {
    let norm = normalize_root(root);
    let wide = to_wide_z(&norm);
    // SAFETY: NUL-terminated root path.
    let kind_raw = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
    let kind = match kind_raw {
        2 => DriveKind::Removable,
        3 => DriveKind::Fixed,
        4 => DriveKind::Network,
        5 => DriveKind::Optical,
        _ => DriveKind::Other,
    };

    let mut label_buf = [0u16; 261];
    let mut fs_buf = [0u16; 64];
    let mut serial = 0u32;
    // SAFETY: Local fixed buffers receive NUL-terminated strings and volume serial.
    let vol_res = unsafe {
        GetVolumeInformationW(
            PCWSTR(wide.as_ptr()),
            Some(&mut label_buf),
            Some(&raw mut serial),
            None,
            None,
            Some(&mut fs_buf),
        )
    };
    let vol_err = if vol_res.is_err() {
        // SAFETY: Reads thread's last Win32 error immediately after failure.
        unsafe { GetLastError().0 }
    } else {
        0
    };
    let label = utf16_z(&label_buf);
    let filesystem = utf16_z(&fs_buf);

    let (mut avail, mut total) = (0u64, 0u64);
    // SAFETY: Out pointers point to stack variables.
    if unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&raw mut avail),
            Some(&raw mut total),
            None,
        )
    }
    .is_err()
    {
        total = 0;
        avail = 0;
    }

    let (mut spc, mut bps, mut fc, mut tc) = (0u32, 0u32, 0u32, 0u32);
    // SAFETY: Out pointers point to stack u32 variables.
    let cluster_size = if unsafe {
        GetDiskFreeSpaceW(
            PCWSTR(wide.as_ptr()),
            Some(&raw mut spc),
            Some(&raw mut bps),
            Some(&raw mut fc),
            Some(&raw mut tc),
        )
    }
    .is_ok()
    {
        spc.saturating_mul(bps)
    } else {
        0
    };

    let mut bitlocker = query_bitlocker_property(&norm);
    if matches!(vol_err, FVE_E_LOCKED_VOLUME | ERROR_LOCKED_VOL_NTFS) {
        bitlocker = BitLockerState::Locked;
    }

    DriveDetails {
        is_system: is_system_drive(&norm),
        root: norm,
        label,
        kind,
        filesystem,
        total,
        free: avail,
        cluster_size,
        serial,
        bitlocker,
    }
}

fn query_bitlocker_property(root: &str) -> BitLockerState {
    let mut key = PROPERTYKEY::default();
    // SAFETY: Queries canonical Property System key by constant name.
    if unsafe { PSGetPropertyKeyFromName(w!("System.Volume.BitLockerProtection"), &raw mut key) }
        .is_err()
    {
        return BitLockerState::Unknown;
    }
    let wide = to_wide_z(root);
    // SAFETY: Reads shell property store for the drive root.
    let store: Result<IPropertyStore, _> =
        unsafe { SHGetPropertyStoreFromParsingName(PCWSTR(wide.as_ptr()), None, GPS_DEFAULT) };
    let Ok(store) = store else {
        return BitLockerState::Unknown;
    };
    // SAFETY: Queries VT_I4 / VT_UI4 protection value and frees PROPVARIANT before returning.
    let Ok(mut prop) = (unsafe { store.GetValue(&key) }) else {
        return BitLockerState::Unknown;
    };
    let code = unsafe {
        let vt = prop.Anonymous.Anonymous.vt.0;
        if vt == 3 || vt == 19 {
            Some(prop.Anonymous.Anonymous.Anonymous.lVal)
        } else {
            None
        }
    };
    // SAFETY: Releases owned PROPVARIANT contents.
    let _ = unsafe { PropVariantClear(&raw mut prop) };
    code.map_or(BitLockerState::Unknown, bitlocker_from_code)
}

/// Opens Windows' standard Format dialog (`SHFormatDrive`). Never formats C:/system drives.
pub fn format_drive(owner: HWND, root: &str) -> Result<(), CoreError> {
    if is_system_drive(root) {
        return Err(CoreError::AccessDenied(format!(
            "Cannot format system drive: {root}"
        )));
    }
    let idx = drive_index(root).ok_or_else(|| CoreError::InvalidPath(root.to_owned()))?;
    // SAFETY: Modal system format dialog parented to `owner`.
    let rc = unsafe { SHFormatDrive(owner, idx, SHFMT_ID_DEFAULT, SHFMT_OPT(0)) };
    if rc == u32::MAX - 2 || rc == u32::MAX - 1 {
        return Err(CoreError::Win32 {
            code: rc,
            path: root.to_owned(),
        });
    }
    Ok(())
}

/// Opens Windows' AutoPlay handler for a removable/optical drive via shell verb.
pub fn open_autoplay(owner: HWND, root: &str) -> Result<(), CoreError> {
    exec_drive_verb(owner, root, "autoplay").or_else(|_| exec_drive_verb(owner, root, "open"))
}

/// Opens Windows' native BitLocker unlock prompt (`unlock-bde`) without touching credentials.
pub fn unlock_bitlocker(owner: HWND, root: &str) -> Result<(), CoreError> {
    exec_drive_verb(owner, root, "unlock-bde")
}

fn exec_drive_verb(owner: HWND, root: &str, verb: &str) -> Result<(), CoreError> {
    let verb_w = to_wide_z(verb);
    let path_w = to_wide_z(&normalize_root(root));
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        hwnd: owner,
        lpVerb: PCWSTR(verb_w.as_ptr()),
        lpFile: PCWSTR(path_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: NUL-terminated verb and root path live past `ShellExecuteExW`.
    unsafe { ShellExecuteExW(&raw mut sei) }.map_err(|e| CoreError::Win32 {
        code: e.code().0 as u32,
        path: root.to_owned(),
    })
}

pub fn normalize_root(root: &str) -> String {
    let trimmed = root.trim().trim_end_matches('\\');
    if let Some(idx) = drive_index(trimmed) {
        format!("{}:\\", (b'A' + idx as u8) as char)
    } else {
        root.trim().to_owned()
    }
}

fn utf16_z(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_system_drive_and_formats_metadata() {
        assert!(is_system_drive("C:\\"));
        assert!(is_system_drive("c:"));
        assert_eq!(drive_index("d:\\"), Some(3));
        assert_eq!(drive_index("invalid"), None);
        assert!(format_drive(HWND::default(), "C:\\").is_err());

        let d = DriveDetails {
            root: "D:\\".into(),
            label: "Data".into(),
            kind: DriveKind::Fixed,
            filesystem: "NTFS".into(),
            total: 1000,
            free: 250,
            cluster_size: 4096,
            serial: 0x1A2B_3C4D,
            bitlocker: bitlocker_from_code(6),
            is_system: false,
        };
        assert_eq!(d.used(), 750);
        assert_eq!(d.serial_formatted(), "1A2B-3C4D");
        assert_eq!(d.bitlocker, BitLockerState::Locked);
        assert_eq!(bitlocker_from_code(0), BitLockerState::Disabled);
        assert_eq!(bitlocker_from_code(1), BitLockerState::Enabled);
        assert_eq!(bitlocker_from_code(99), BitLockerState::Unknown);
    }
}
