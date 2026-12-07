//! Windows Portable Devices (MTP/WPD) enumeration, directory listing, and thumbnails.
//! All COM calls initialize MTA (`COINIT_MULTITHREADED`) and run off the UI thread.

use std::ffi::c_void;

use crate::list::{CancelToken, FileEntry};
use crate::path::to_wide_z;
use crate::wpd_path::{MtpDevice, MtpKind};
use crate::CoreError;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Devices::PortableDevices::{
    IPortableDevice, IPortableDeviceContent, IPortableDeviceKeyCollection, IPortableDeviceManager,
    IPortableDeviceProperties, IPortableDeviceValues, PortableDeviceFTM,
    PortableDeviceKeyCollection, PortableDeviceManager, PortableDeviceValues,
    WPD_CLIENT_MAJOR_VERSION, WPD_CLIENT_MINOR_VERSION, WPD_CLIENT_NAME, WPD_CONTENT_TYPE_FOLDER,
    WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT, WPD_DEVICE_OBJECT_ID, WPD_DEVICE_TYPE,
    WPD_DEVICE_TYPE_CAMERA, WPD_DEVICE_TYPE_MEDIA_PLAYER, WPD_DEVICE_TYPE_PHONE,
    WPD_OBJECT_CONTENT_TYPE, WPD_OBJECT_DATE_MODIFIED, WPD_OBJECT_NAME, WPD_OBJECT_SIZE,
};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::Time::SystemTimeToFileTime;

#[path = "wpd_thumb.rs"]
mod thumb;
pub use thumb::fetch_thumbnail_by_path;

const E_ACCESSDENIED_U32: u32 = 0x8007_0005;
const E_WPD_DEVICE_NOT_OPEN_U32: u32 = 0x802A_0001;
const E_BUSY_U32: u32 = 0x8007_00AA;

pub(crate) struct ComMta(bool);

impl ComMta {
    pub fn enter() -> Self {
        // SAFETY: Initializes an MTA apartment scoped to the current worker function.
        let r = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(r.is_ok())
    }
}

impl Drop for ComMta {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances the `CoInitializeEx` initialized in `enter`.
            unsafe { CoUninitialize() };
        }
    }
}

pub(crate) fn map_wpd_err(e: &windows::core::Error, what: &str) -> CoreError {
    let code = e.code().0 as u32;
    match code {
        E_ACCESSDENIED_U32 | E_WPD_DEVICE_NOT_OPEN_U32 | E_BUSY_U32 => CoreError::InvalidPath(
            format!("Device locked or disconnected ({what}) — unlock screen and retry"),
        ),
        _ => CoreError::Win32 {
            code,
            path: what.to_owned(),
        },
    }
}

fn pwstr_to_string_free(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: Caller owns the CoTaskMem-allocated UTF-16 buffer returned by WPD.
    let s = unsafe { p.to_string() }.unwrap_or_default();
    // SAFETY: Frees CoTaskMem string returned by WPD.
    unsafe { CoTaskMemFree(Some(p.0.cast::<c_void>())) };
    s
}

fn client_info() -> Result<IPortableDeviceValues, CoreError> {
    // SAFETY: Creates WPD client info property bag.
    unsafe {
        let info: IPortableDeviceValues =
            CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| map_wpd_err(&e, "client_info"))?;
        let _ = info.SetStringValue(
            &WPD_CLIENT_NAME,
            PCWSTR(to_wide_z("Luna Explorer").as_ptr()),
        );
        let _ = info.SetUnsignedLargeIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 0);
        let _ = info.SetUnsignedLargeIntegerValue(&WPD_CLIENT_MINOR_VERSION, 2);
        Ok(info)
    }
}

pub(crate) fn open_device(
    device_id: &str,
) -> Result<(IPortableDevice, IPortableDeviceContent), CoreError> {
    let wide = to_wide_z(device_id);
    let info = client_info()?;
    // SAFETY: Opens the WPD device with `PortableDeviceFTM` (MTA-safe) and retrieves Content.
    unsafe {
        let dev: IPortableDevice = CoCreateInstance(&PortableDeviceFTM, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| map_wpd_err(&e, device_id))?;
        dev.Open(PCWSTR(wide.as_ptr()), &info)
            .map_err(|e| map_wpd_err(&e, device_id))?;
        let content = dev.Content().map_err(|e| map_wpd_err(&e, device_id))?;
        Ok((dev, content))
    }
}

fn device_friendly_name(mgr: &IPortableDeviceManager, wide_id: PCWSTR) -> String {
    let mut len = 0u32;
    // SAFETY: Queries required buffer length then fills UTF-16 friendly device name.
    unsafe {
        if mgr
            .GetDeviceFriendlyName(wide_id, PWSTR::null(), &raw mut len)
            .is_err()
            || len == 0
        {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize];
        if mgr
            .GetDeviceFriendlyName(wide_id, PWSTR(buf.as_mut_ptr()), &raw mut len)
            .is_ok()
        {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..end])
        } else {
            String::new()
        }
    }
}

fn probe_device_kind(device_id: &str) -> MtpKind {
    let Ok((_, content)) = open_device(device_id) else {
        return MtpKind::Phone;
    };
    // SAFETY: Reads `WPD_DEVICE_TYPE` from root `DEVICE` properties cleanly.
    unsafe {
        let Ok(props) = content.Properties() else {
            return MtpKind::Phone;
        };
        let Ok(keys): Result<IPortableDeviceKeyCollection, _> =
            CoCreateInstance(&PortableDeviceKeyCollection, None, CLSCTX_INPROC_SERVER)
        else {
            return MtpKind::Phone;
        };
        let _ = keys.Add(&WPD_DEVICE_TYPE);
        let Ok(vals) = props.GetValues(WPD_DEVICE_OBJECT_ID, &keys) else {
            return MtpKind::Phone;
        };
        let kind_val = vals.GetUnsignedIntegerValue(&WPD_DEVICE_TYPE).unwrap_or(0) as i32;
        if kind_val == WPD_DEVICE_TYPE_CAMERA.0 {
            MtpKind::Camera
        } else if kind_val == WPD_DEVICE_TYPE_PHONE.0 {
            MtpKind::Phone
        } else if kind_val == WPD_DEVICE_TYPE_MEDIA_PLAYER.0 {
            MtpKind::Media
        } else {
            MtpKind::Phone
        }
    }
}

/// Enumerates connected MTP/WPD portable devices. Safe to call off UI thread.
pub fn list_devices() -> Vec<MtpDevice> {
    let _com = ComMta::enter();
    // SAFETY: Queries WPD device manager in two passes and frees each returned PNP ID string.
    unsafe {
        let Ok(mgr): Result<IPortableDeviceManager, _> =
            CoCreateInstance(&PortableDeviceManager, None, CLSCTX_INPROC_SERVER)
        else {
            return Vec::new();
        };
        let mut count = 0u32;
        if mgr
            .GetDevices(std::ptr::null_mut(), &raw mut count)
            .is_err()
            || count == 0
        {
            return Vec::new();
        }
        let mut raw_ids = vec![PWSTR::null(); count as usize];
        if mgr
            .GetDevices(raw_ids.as_mut_ptr(), &raw mut count)
            .is_err()
        {
            return Vec::new();
        }
        raw_ids.truncate(count as usize);
        let mut out = Vec::with_capacity(raw_ids.len());
        for pw in raw_ids {
            if pw.is_null() {
                continue;
            }
            let wide_ref = pw.as_wide();
            let id = String::from_utf16_lossy(wide_ref);
            let name = {
                let n = device_friendly_name(&mgr, PCWSTR(pw.0));
                if n.is_empty() {
                    "Portable Device".to_owned()
                } else {
                    n
                }
            };
            CoTaskMemFree(Some(pw.0.cast::<c_void>()));
            let kind = probe_device_kind(&id);
            out.push(MtpDevice { id, name, kind });
        }
        out
    }
}

pub(crate) fn parse_wpd_date(raw: &str) -> u64 {
    // WPD uses "YYYY/MM/DD:HH:MM:SS.mmm" (or "YYYY-MM-DD HH:MM:SS").
    let digits: Vec<u16> = raw
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .take(6)
        .filter_map(|s| s.parse().ok())
        .collect();
    if digits.len() < 3 {
        return 0;
    }
    let st = SYSTEMTIME {
        wYear: digits[0],
        wMonth: digits[1],
        wDay: digits[2],
        wHour: *digits.get(3).unwrap_or(&0),
        wMinute: *digits.get(4).unwrap_or(&0),
        wSecond: *digits.get(5).unwrap_or(&0),
        ..Default::default()
    };
    let mut ft = FILETIME::default();
    // SAFETY: Converts valid stack SYSTEMTIME into FILETIME.
    if unsafe { SystemTimeToFileTime(&raw const st, &raw mut ft) }.is_ok() {
        (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
    } else {
        0
    }
}

pub(crate) fn child_ids(
    content: &IPortableDeviceContent,
    parent_id: &str,
    cancel: Option<&CancelToken>,
) -> Result<Vec<String>, CoreError> {
    let wparent = to_wide_z(parent_id);
    // SAFETY: Enumerates direct WPD child object IDs under `parent_id`.
    unsafe {
        let enum_ids = content
            .EnumObjects(0, PCWSTR(wparent.as_ptr()), None)
            .map_err(|e| map_wpd_err(&e, parent_id))?;
        let mut out = Vec::new();
        let mut buf = [PWSTR::null(); 32];
        loop {
            if cancel.is_some_and(CancelToken::is_cancelled) {
                break;
            }
            let mut fetched = 0u32;
            let hr = enum_ids.Next(&mut buf, &raw mut fetched);
            for pw in buf.iter_mut().take(fetched as usize) {
                let id = pwstr_to_string_free(*pw);
                *pw = PWSTR::null();
                if !id.is_empty() {
                    out.push(id);
                }
            }
            if hr.0 != 0 || fetched == 0 {
                break;
            }
        }
        Ok(out)
    }
}

pub(crate) fn resolve_object_id(
    content: &IPortableDeviceContent,
    props: &IPortableDeviceProperties,
    segments: &[String],
    cancel: Option<&CancelToken>,
) -> Result<String, CoreError> {
    let mut cur = "DEVICE".to_owned();
    // SAFETY: Creates reusable property-key collection containing only `WPD_OBJECT_NAME`.
    let keys: IPortableDeviceKeyCollection = unsafe {
        let k: IPortableDeviceKeyCollection =
            CoCreateInstance(&PortableDeviceKeyCollection, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| map_wpd_err(&e, "keys"))?;
        let _ = k.Add(&WPD_OBJECT_NAME);
        k
    };
    for seg in segments {
        let ids = child_ids(content, &cur, cancel)?;
        let mut matched = None;
        for id in ids {
            if cancel.is_some_and(CancelToken::is_cancelled) {
                return Err(CoreError::InvalidPath("Cancelled".into()));
            }
            let wide_id = to_wide_z(&id);
            // SAFETY: Reads `WPD_OBJECT_NAME` of candidate object `id`.
            let name = unsafe {
                props
                    .GetValues(PCWSTR(wide_id.as_ptr()), &keys)
                    .ok()
                    .and_then(|v| v.GetStringValue(&WPD_OBJECT_NAME).ok())
                    .map(pwstr_to_string_free)
            }
            .unwrap_or_default();
            if name.eq_ignore_ascii_case(seg) {
                matched = Some(id);
                break;
            }
        }
        cur =
            matched.ok_or_else(|| CoreError::InvalidPath(format!("Not found on device: {seg}")))?;
    }
    Ok(cur)
}

/// Lists children under `segments` inside `device_id`. Empty root means device is locked/has no storage.
pub fn list_folder(
    device_id: &str,
    segments: &[String],
    cancel: &CancelToken,
) -> Result<Vec<FileEntry>, CoreError> {
    let _com = ComMta::enter();
    let (_dev, content) = open_device(device_id)?;
    // SAFETY: Queries WPD folder contents and object metadata cleanly on MTA thread.
    unsafe {
        let props = content
            .Properties()
            .map_err(|e| map_wpd_err(&e, device_id))?;
        let parent_id = resolve_object_id(&content, &props, segments, Some(cancel))?;
        let ids = child_ids(&content, &parent_id, Some(cancel))?;
        if segments.is_empty() && ids.is_empty() && !cancel.is_cancelled() {
            return Err(CoreError::InvalidPath(
                "No storage accessible — unlock your device screen or allow file transfer".into(),
            ));
        }
        let keys: IPortableDeviceKeyCollection =
            CoCreateInstance(&PortableDeviceKeyCollection, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| map_wpd_err(&e, "keys"))?;
        for k in [
            &WPD_OBJECT_NAME,
            &WPD_OBJECT_CONTENT_TYPE,
            &WPD_OBJECT_SIZE,
            &WPD_OBJECT_DATE_MODIFIED,
        ] {
            let _ = keys.Add(k);
        }
        let mut entries = Vec::with_capacity(ids.len());
        for id in ids {
            if cancel.is_cancelled() {
                break;
            }
            let wide_id = to_wide_z(&id);
            let Ok(vals) = props.GetValues(PCWSTR(wide_id.as_ptr()), &keys) else {
                continue;
            };
            let name = vals
                .GetStringValue(&WPD_OBJECT_NAME)
                .ok()
                .map(pwstr_to_string_free)
                .filter(|n| !n.is_empty())
                .unwrap_or(id);
            let ctype = vals
                .GetGuidValue(&WPD_OBJECT_CONTENT_TYPE)
                .unwrap_or_default();
            let is_dir =
                ctype == WPD_CONTENT_TYPE_FOLDER || ctype == WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT;
            let size = if is_dir {
                0
            } else {
                vals.GetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE)
                    .unwrap_or(0)
            };
            let modified = vals
                .GetStringValue(&WPD_OBJECT_DATE_MODIFIED)
                .ok()
                .map(pwstr_to_string_free)
                .map_or(0, |s| parse_wpd_date(&s));
            entries.push(FileEntry {
                name,
                size,
                modified,
                created: 0,
                attrs: 0,
                is_dir,
            });
        }
        Ok(entries)
    }
}
