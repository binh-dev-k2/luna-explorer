//! SetupAPI and Configuration Manager (`cfgmgr32`) parent devnode lookup for safe eject.

use std::ffi::c_void;

use super::{
    device_number, SpDeviceInterfaceData, SpDevinfoData, CR_REMOVE_VETOED, CR_SUCCESS,
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, GUID_DEVINTERFACE_DISK,
};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, MAX_PATH};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::STORAGE_DEVICE_NUMBER;

#[link(name = "cfgmgr32")]
extern "system" {
    pub(super) fn CM_Get_Parent(pdn_dev_inst: *mut u32, dn_dev_inst: u32, ul_flags: u32) -> u32;
    pub(super) fn CM_Request_Device_EjectW(
        dn_dev_inst: u32,
        p_veto_type: *mut u32,
        psz_veto_name: *mut u16,
        ul_name_length: u32,
        ul_flags: u32,
    ) -> u32;
}

#[link(name = "setupapi")]
extern "system" {
    fn SetupDiGetClassDevsW(
        class_guid: *const [u8; 16],
        enumerator: *const u16,
        hwnd_parent: *mut c_void,
        flags: u32,
    ) -> isize;
    fn SetupDiDestroyDeviceInfoList(device_info_set: isize) -> i32;
    fn SetupDiEnumDeviceInterfaces(
        device_info_set: isize,
        device_info_data: *const c_void,
        interface_class_guid: *const [u8; 16],
        member_index: u32,
        device_interface_data: *mut SpDeviceInterfaceData,
    ) -> i32;
    fn SetupDiGetDeviceInterfaceDetailW(
        device_info_set: isize,
        device_interface_data: *const SpDeviceInterfaceData,
        detail_data: *mut u8,
        detail_size: u32,
        required_size: *mut u32,
        device_info_data: *mut SpDevinfoData,
    ) -> i32;
}

pub(super) fn find_parent_devinst(target: STORAGE_DEVICE_NUMBER) -> Option<u32> {
    let disk_guid = GUID_DEVINTERFACE_DISK;
    // SAFETY: Enumerates present disk device interfaces via SetupAPI.
    let hdev = unsafe {
        SetupDiGetClassDevsW(
            &raw const disk_guid,
            std::ptr::null(),
            std::ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if hdev == -1 {
        return None;
    }
    let mut found = None;
    let mut idx = 0u32;
    let mut if_data = SpDeviceInterfaceData {
        cb_size: std::mem::size_of::<SpDeviceInterfaceData>() as u32,
        interface_class_guid: [0; 16],
        flags: 0,
        reserved: 0,
    };
    while unsafe {
        SetupDiEnumDeviceInterfaces(
            hdev,
            std::ptr::null(),
            &raw const disk_guid,
            idx,
            &raw mut if_data,
        )
    } != 0
    {
        idx += 1;
        let mut req = 0u32;
        // SAFETY: Queries required detail buffer size.
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                hdev,
                &raw const if_data,
                std::ptr::null_mut(),
                0,
                &raw mut req,
                std::ptr::null_mut(),
            );
        }
        if !(8..=4096).contains(&req) {
            continue;
        }
        let mut buf = vec![0u8; req as usize];
        // SP_DEVICE_INTERFACE_DETAIL_DATA_W.cbSize is 8 on 64-bit Windows.
        buf[..4].copy_from_slice(&8u32.to_le_bytes());
        let mut dev_data = SpDevinfoData {
            cb_size: std::mem::size_of::<SpDevinfoData>() as u32,
            class_guid: [0; 16],
            dev_inst: 0,
            reserved: 0,
        };
        // SAFETY: `buf` is sized to `req` with valid cbSize header.
        if unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                hdev,
                &raw const if_data,
                buf.as_mut_ptr(),
                req,
                &raw mut req,
                &raw mut dev_data,
            )
        } == 0
        {
            continue;
        }
        let path_w: Vec<u16> = buf[4..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        // SAFETY: Opens disk interface read-only to check STORAGE_DEVICE_NUMBER.
        let disk = unsafe {
            CreateFileW(
                PCWSTR(path_w.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            )
        };
        let Ok(disk) = disk else { continue };
        let num = device_number(disk);
        // SAFETY: Closes disk interface handle.
        unsafe {
            let _ = CloseHandle(disk);
        }
        if let Some(n) = num {
            if n.DeviceType == target.DeviceType && n.DeviceNumber == target.DeviceNumber {
                let mut parent = 0u32;
                // SAFETY: Gets parent USB/SATA bridge devinst.
                if unsafe { CM_Get_Parent(&raw mut parent, dev_data.dev_inst, 0) } == CR_SUCCESS {
                    found = Some(parent);
                }
                break;
            }
        }
    }
    // SAFETY: Frees SetupAPI enumeration handle.
    unsafe {
        SetupDiDestroyDeviceInfoList(hdev);
    }
    found
}

pub(super) fn try_probe_veto(devinst: u32) -> Option<String> {
    let mut veto_type = 0u32;
    let mut veto_buf = [0u16; MAX_PATH as usize];
    // SAFETY: Queries veto reason when lock already failed.
    let cr = unsafe {
        CM_Request_Device_EjectW(
            devinst,
            &raw mut veto_type,
            veto_buf.as_mut_ptr(),
            veto_buf.len() as u32,
            0,
        )
    };
    if cr == CR_REMOVE_VETOED {
        let s = utf16_z(&veto_buf);
        (!s.is_empty()).then_some(s)
    } else {
        None
    }
}

pub(super) fn utf16_z(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}
