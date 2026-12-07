//! Upload, folder creation, rename, and recursive delete operations on MTP/WPD devices.

use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::Path;

use crate::list::CancelToken;
use crate::path::to_wide_z;
use crate::wpd::{map_wpd_err, open_device, resolve_object_id, ComMta};
use crate::wpd_ops::{free_pwstr, MtpProgress};
use crate::CoreError;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Devices::PortableDevices::{
    IPortableDeviceContent, IPortableDevicePropVariantCollection, IPortableDeviceValues,
    PortableDevicePropVariantCollection, PortableDeviceValues,
    PORTABLE_DEVICE_DELETE_WITH_RECURSION, WPD_CONTENT_TYPE_FOLDER, WPD_OBJECT_CONTENT_TYPE,
    WPD_OBJECT_NAME, WPD_OBJECT_PARENT_ID, WPD_OBJECT_SIZE,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, IStream, CLSCTX_INPROC_SERVER, STGC_DEFAULT};

fn create_child_folder(
    content: &IPortableDeviceContent,
    parent_id: &str,
    name: &str,
) -> Result<String, CoreError> {
    // SAFETY: Creates a WPD folder object under `parent_id`.
    unsafe {
        let vals: IPortableDeviceValues =
            CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| map_wpd_err(&e, name))?;
        vals.SetStringValue(&WPD_OBJECT_PARENT_ID, PCWSTR(to_wide_z(parent_id).as_ptr()))
            .map_err(|e| map_wpd_err(&e, name))?;
        vals.SetStringValue(&WPD_OBJECT_NAME, PCWSTR(to_wide_z(name).as_ptr()))
            .map_err(|e| map_wpd_err(&e, name))?;
        vals.SetGuidValue(&WPD_OBJECT_CONTENT_TYPE, &WPD_CONTENT_TYPE_FOLDER)
            .map_err(|e| map_wpd_err(&e, name))?;
        let mut new_id = PWSTR::null();
        content
            .CreateObjectWithPropertiesOnly(&vals, &raw mut new_id)
            .map_err(|e| map_wpd_err(&e, name))?;
        Ok(free_pwstr(new_id))
    }
}

fn upload_entry<P>(
    content: &IPortableDeviceContent,
    src: &Path,
    parent_id: &str,
    progress: &mut P,
    done: &mut usize,
    total: usize,
    cancel: &CancelToken,
) -> Result<bool, CoreError>
where
    P: FnMut(MtpProgress),
{
    if cancel.is_cancelled() {
        return Ok(false);
    }
    let name = src
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| CoreError::InvalidPath(src.to_string_lossy().into_owned()))?;
    if src.is_dir() {
        let sub_id = create_child_folder(content, parent_id, name)?;
        let rd = fs::read_dir(src).map_err(|e| {
            CoreError::from_win32(e.raw_os_error().unwrap_or(0) as u32, &src.to_string_lossy())
        })?;
        for ent in rd.flatten() {
            if !upload_entry(content, &ent.path(), &sub_id, progress, done, total, cancel)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    *done += 1;
    progress(MtpProgress {
        done: *done,
        total: total.max(*done),
        current: name.to_owned(),
    });
    let mut file = OpenOptions::new().read(true).open(src).map_err(|e| {
        CoreError::from_win32(e.raw_os_error().unwrap_or(0) as u32, &src.to_string_lossy())
    })?;
    let len = file.metadata().map_or(0, |m| m.len());
    // SAFETY: Streams local file contents into new WPD object under `parent_id`.
    unsafe {
        let vals: IPortableDeviceValues =
            CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| map_wpd_err(&e, name))?;
        vals.SetStringValue(&WPD_OBJECT_PARENT_ID, PCWSTR(to_wide_z(parent_id).as_ptr()))
            .map_err(|e| map_wpd_err(&e, name))?;
        vals.SetStringValue(&WPD_OBJECT_NAME, PCWSTR(to_wide_z(name).as_ptr()))
            .map_err(|e| map_wpd_err(&e, name))?;
        vals.SetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE, len)
            .map_err(|e| map_wpd_err(&e, name))?;
        let mut opt_buf = 0u32;
        let mut stream: Option<IStream> = None;
        content
            .CreateObjectWithPropertiesAndData(
                &vals,
                &raw mut stream,
                &raw mut opt_buf,
                std::ptr::null_mut(),
            )
            .map_err(|e| map_wpd_err(&e, name))?;
        let stream = stream.ok_or_else(|| CoreError::InvalidPath("No WPD write stream".into()))?;
        let chunk_sz = opt_buf.clamp(64 * 1024, 512 * 1024) as usize;
        let mut buf = vec![0u8; chunk_sz];
        loop {
            if cancel.is_cancelled() {
                return Ok(false);
            }
            let n = file.read(&mut buf).map_err(|e| {
                CoreError::from_win32(e.raw_os_error().unwrap_or(0) as u32, &src.to_string_lossy())
            })?;
            if n == 0 {
                break;
            }
            let mut written = 0u32;
            stream
                .Write(
                    buf.as_ptr().cast::<c_void>(),
                    n as u32,
                    Some(&raw mut written),
                )
                .ok()
                .map_err(|e| map_wpd_err(&e, name))?;
        }
        stream
            .Commit(STGC_DEFAULT)
            .map_err(|e| map_wpd_err(&e, name))?;
    }
    Ok(true)
}

/// Uploads PC files/folders (`src_paths`) to `dst_segments` on `device_id` with progress & cancel.
pub fn upload_to_device<P>(
    src_paths: &[String],
    device_id: &str,
    dst_segments: &[String],
    mut progress: P,
    cancel: &CancelToken,
) -> Result<usize, CoreError>
where
    P: FnMut(MtpProgress),
{
    let _com = ComMta::enter();
    let (_dev, content) = open_device(device_id)?;
    // SAFETY: Acquires properties to locate `dst_segments`.
    let props = unsafe {
        content
            .Properties()
            .map_err(|e| map_wpd_err(&e, device_id))?
    };
    let parent_id = resolve_object_id(&content, &props, dst_segments, Some(cancel))?;
    let mut done = 0usize;
    let total = src_paths.len().max(1);
    for src in src_paths {
        if !upload_entry(
            &content,
            Path::new(src),
            &parent_id,
            &mut progress,
            &mut done,
            total,
            cancel,
        )? {
            break;
        }
    }
    Ok(done)
}

pub fn create_folder_on_device(
    device_id: &str,
    parent_segments: &[String],
    name: &str,
) -> Result<(), CoreError> {
    let _com = ComMta::enter();
    let (_dev, content) = open_device(device_id)?;
    // SAFETY: Resolves parent folder on device and creates child directory.
    let props = unsafe {
        content
            .Properties()
            .map_err(|e| map_wpd_err(&e, device_id))?
    };
    let parent_id = resolve_object_id(&content, &props, parent_segments, None)?;
    let _ = create_child_folder(&content, &parent_id, name)?;
    Ok(())
}

pub fn rename_on_device(
    device_id: &str,
    item_segments: &[String],
    new_name: &str,
) -> Result<(), CoreError> {
    let _com = ComMta::enter();
    let (_dev, content) = open_device(device_id)?;
    // SAFETY: Sets `WPD_OBJECT_NAME` on the resolved WPD object.
    unsafe {
        let props = content
            .Properties()
            .map_err(|e| map_wpd_err(&e, device_id))?;
        let obj_id = resolve_object_id(&content, &props, item_segments, None)?;
        let vals: IPortableDeviceValues =
            CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| map_wpd_err(&e, new_name))?;
        vals.SetStringValue(&WPD_OBJECT_NAME, PCWSTR(to_wide_z(new_name).as_ptr()))
            .map_err(|e| map_wpd_err(&e, new_name))?;
        let _ = props
            .SetValues(PCWSTR(to_wide_z(&obj_id).as_ptr()), &vals)
            .map_err(|e| map_wpd_err(&e, new_name))?;
    }
    Ok(())
}

pub fn delete_on_device(
    device_id: &str,
    items_segs: &[Vec<String>],
    cancel: &CancelToken,
) -> Result<(), CoreError> {
    let _com = ComMta::enter();
    let (_dev, content) = open_device(device_id)?;
    // SAFETY: Resolves object IDs and deletes recursively from device (no Recycle Bin).
    unsafe {
        let props = content
            .Properties()
            .map_err(|e| map_wpd_err(&e, device_id))?;
        let list: IPortableDevicePropVariantCollection = CoCreateInstance(
            &PortableDevicePropVariantCollection,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .map_err(|e| map_wpd_err(&e, device_id))?;
        for segs in items_segs {
            if cancel.is_cancelled() {
                return Ok(());
            }
            let obj_id = resolve_object_id(&content, &props, segs, Some(cancel))?;
            let pv = PROPVARIANT::from(obj_id.as_str());
            list.Add(&raw const pv)
                .map_err(|e| map_wpd_err(&e, &obj_id))?;
        }
        content
            .Delete(
                PORTABLE_DEVICE_DELETE_WITH_RECURSION.0 as u32,
                &list,
                std::ptr::null_mut(),
            )
            .map_err(|e| map_wpd_err(&e, device_id))
    }
}
