//! Safe drive ejection for USB, SD, optical (CD/DVD), and mounted virtual drives.
//! Uses `CM_Request_Device_EjectW` (with veto reporting) and `IOCTL_STORAGE_EJECT_MEDIA`.
//! Never forces removal when applications hold open handles.

use crate::drive_info::drive_index;
use crate::path::to_wide_z;
use crate::places::DriveKind;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, MAX_PATH};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{
    FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, FSCTL_UNLOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA,
    IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER,
};
use windows::Win32::System::IO::DeviceIoControl;

#[path = "drive_eject_dev.rs"]
mod dev;
use dev::{find_parent_devinst, try_probe_veto, utf16_z, CM_Request_Device_EjectW};

const GENERIC_READ_FLAG: u32 = 0x8000_0000;
const CR_SUCCESS: u32 = 0;
const CR_REMOVE_VETOED: u32 = 0x17;
const DIGCF_PRESENT: u32 = 0x2;
const DIGCF_DEVICEINTERFACE: u32 = 0x10;
const GUID_DEVINTERFACE_DISK: [u8; 16] = [
    0x07, 0x67, 0xF5, 0x53, 0xEF, 0xB6, 0xD0, 0x11, 0x94, 0xF2, 0x00, 0xA0, 0xC9, 0x1E, 0xFB, 0x8B,
];

#[repr(C)]
struct SpDevinfoData {
    cb_size: u32,
    class_guid: [u8; 16],
    dev_inst: u32,
    reserved: usize,
}

#[repr(C)]
struct SpDeviceInterfaceData {
    cb_size: u32,
    interface_class_guid: [u8; 16],
    flags: u32,
    reserved: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EjectOutcome {
    Ejected,
    InUse { blockers: Vec<String> },
    NotSupported,
    Failed(String),
}

/// Returns `true` for removable USB/SD, optical CD/DVD, or mountable non-system media.
pub fn is_ejectable(kind: DriveKind) -> bool {
    matches!(kind, DriveKind::Removable | DriveKind::Optical)
}

/// Formats a user-facing message explaining why a drive could not be safely ejected.
pub fn format_in_use_message(root: &str, blockers: &[String]) -> String {
    if blockers.is_empty() {
        format!("Cannot safely eject {root}: files are currently open on this drive.")
    } else {
        format!(
            "Cannot safely eject {root}: in use by {}.",
            blockers.join(", ")
        )
    }
}

/// Attempts a safe eject of `root` (`X:\`). Never forces removal if a file is open.
pub fn eject_drive(root: &str, kind: DriveKind) -> EjectOutcome {
    let Some(idx) = drive_index(root) else {
        return EjectOutcome::NotSupported;
    };
    let letter = (b'A' + idx as u8) as char;
    let vol_path = format!("\\\\.\\{letter}:");
    let Some(vol) = open_volume(&vol_path) else {
        return EjectOutcome::Failed(format!("Cannot open volume {letter}:"));
    };

    if kind == DriveKind::Optical {
        let out = eject_optical(vol, &vol_path);
        // SAFETY: Closes owned volume handle.
        unsafe {
            let _ = CloseHandle(vol);
        }
        return out;
    }

    let dev_num = device_number(vol);
    let mut locked = lock_volume(vol);
    if !locked {
        // SAFETY: Closes owned volume handle before reporting in-use state.
        unsafe {
            let _ = CloseHandle(vol);
        }
        return EjectOutcome::InUse {
            blockers: dev_num
                .and_then(|n| find_parent_devinst(n).and_then(try_probe_veto))
                .into_iter()
                .collect(),
        };
    }
    let _ = dismount_volume(vol);

    if let Some(num) = dev_num {
        if let Some(parent) = find_parent_devinst(num) {
            // Release volume lock handle right before PnP eject so CM_Request_Device_EjectW succeeds.
            // SAFETY: Closes owned volume handle.
            unsafe {
                let _ = CloseHandle(vol);
            }
            locked = false;
            let _ = locked;
            let mut veto_type = 0u32;
            let mut veto_buf = [0u16; MAX_PATH as usize];
            // SAFETY: Valid parent devnode and writable veto buffer.
            let cr = unsafe {
                CM_Request_Device_EjectW(
                    parent,
                    &raw mut veto_type,
                    veto_buf.as_mut_ptr(),
                    veto_buf.len() as u32,
                    0,
                )
            };
            return match cr {
                CR_SUCCESS => EjectOutcome::Ejected,
                CR_REMOVE_VETOED => {
                    let veto = utf16_z(&veto_buf);
                    EjectOutcome::InUse {
                        blockers: (!veto.is_empty()).then_some(veto).into_iter().collect(),
                    }
                }
                code => EjectOutcome::Failed(format!("CM_Request_Device_EjectW error {code:#x}")),
            };
        }
    }

    let res = if ioctl_eject(vol) {
        EjectOutcome::Ejected
    } else {
        // SAFETY: Reads thread's Win32 error after DeviceIoControl failure.
        let code = unsafe { GetLastError().0 };
        EjectOutcome::Failed(format!("Eject failed (error {code})"))
    };
    if locked {
        let _ = unlock_volume(vol);
    }
    // SAFETY: Closes owned volume handle.
    unsafe {
        let _ = CloseHandle(vol);
    }
    res
}

fn eject_optical(vol: HANDLE, _path: &str) -> EjectOutcome {
    if !lock_volume(vol) {
        return EjectOutcome::InUse {
            blockers: Vec::new(),
        };
    }
    let _ = dismount_volume(vol);
    let ok = ioctl_eject(vol);
    let _ = unlock_volume(vol);
    if ok {
        EjectOutcome::Ejected
    } else {
        EjectOutcome::Failed("Could not eject optical tray".into())
    }
}

fn open_volume(path: &str) -> Option<HANDLE> {
    let w = to_wide_z(path);
    // SAFETY: Opens volume handle for FSCTL/IOCTL eject queries.
    unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            GENERIC_READ_FLAG,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    }
    .ok()
}

fn ioctl_simple(vol: HANDLE, code: u32) -> bool {
    let mut returned = 0u32;
    // SAFETY: Synchronous zero-buffer IOCTL on an open volume handle.
    unsafe { DeviceIoControl(vol, code, None, 0, None, 0, Some(&raw mut returned), None) }.is_ok()
}

fn lock_volume(vol: HANDLE) -> bool {
    ioctl_simple(vol, FSCTL_LOCK_VOLUME)
}
fn dismount_volume(vol: HANDLE) -> bool {
    ioctl_simple(vol, FSCTL_DISMOUNT_VOLUME)
}
fn unlock_volume(vol: HANDLE) -> bool {
    ioctl_simple(vol, FSCTL_UNLOCK_VOLUME)
}
fn ioctl_eject(vol: HANDLE) -> bool {
    ioctl_simple(vol, IOCTL_STORAGE_EJECT_MEDIA)
}

fn device_number(vol: HANDLE) -> Option<STORAGE_DEVICE_NUMBER> {
    let mut info = STORAGE_DEVICE_NUMBER::default();
    let mut returned = 0u32;
    // SAFETY: Stack STORAGE_DEVICE_NUMBER buffer matches expected output size.
    unsafe {
        DeviceIoControl(
            vol,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some((&raw mut info).cast()),
            std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&raw mut returned),
            None,
        )
    }
    .ok()
    .map(|()| info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eject_eligibility_and_veto_formatting() {
        assert!(is_ejectable(DriveKind::Removable));
        assert!(is_ejectable(DriveKind::Optical));
        assert!(!is_ejectable(DriveKind::Fixed));
        assert!(!is_ejectable(DriveKind::Network));

        assert_eq!(
            format_in_use_message("E:\\", &[]),
            "Cannot safely eject E:\\: files are currently open on this drive."
        );
        assert_eq!(
            format_in_use_message("E:\\", &["Code.exe".into(), "cmd.exe".into()]),
            "Cannot safely eject E:\\: in use by Code.exe, cmd.exe."
        );
    }
}
