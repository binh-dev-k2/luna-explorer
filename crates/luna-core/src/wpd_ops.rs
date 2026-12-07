//! Transfer (download/upload with progress & cancel), delete, rename, create folder,
//! and temp read-only preview extraction on MTP/WPD devices.

use std::ffi::c_void;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use crate::list::CancelToken;
use crate::ops::{
    number_collision_name, perform_tracked, ConflictChoice, ConflictInfo, OpKind, OpRequest,
};
use crate::path::{join, to_wide_z};
use crate::wpd::{child_ids, map_wpd_err, open_device, parse_wpd_date, resolve_object_id, ComMta};
use crate::wpd_path::temp_readonly_path;
use crate::CoreError;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Devices::PortableDevices::{
    IPortableDeviceContent, IPortableDeviceKeyCollection, IPortableDeviceProperties,
    PortableDeviceKeyCollection, WPD_CONTENT_TYPE_FOLDER, WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT,
    WPD_OBJECT_CONTENT_TYPE, WPD_OBJECT_DATE_MODIFIED, WPD_OBJECT_NAME, WPD_OBJECT_SIZE,
    WPD_RESOURCE_DEFAULT,
};
use windows::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_READONLY};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IStream, CLSCTX_INPROC_SERVER};

#[path = "wpd_upload.rs"]
mod upload;
pub use upload::{create_folder_on_device, delete_on_device, rename_on_device, upload_to_device};

#[derive(Clone, Debug)]
pub struct MtpProgress {
    pub done: usize,
    pub total: usize,
    pub current: String,
}

pub(crate) fn free_pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: Caller owns WPD-allocated UTF-16 string.
    let s = unsafe { p.to_string() }.unwrap_or_default();
    // SAFETY: Releases WPD string allocation.
    unsafe { CoTaskMemFree(Some(p.0.cast::<c_void>())) };
    s
}

fn obj_meta(
    props: &IPortableDeviceProperties,
    obj_id: &str,
) -> Result<(String, bool, u64, u64), CoreError> {
    let wobj = to_wide_z(obj_id);
    // SAFETY: Reads object name, content type, size, and mtime from WPD properties.
    unsafe {
        let keys: IPortableDeviceKeyCollection =
            CoCreateInstance(&PortableDeviceKeyCollection, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| map_wpd_err(&e, obj_id))?;
        for k in [
            &WPD_OBJECT_NAME,
            &WPD_OBJECT_CONTENT_TYPE,
            &WPD_OBJECT_SIZE,
            &WPD_OBJECT_DATE_MODIFIED,
        ] {
            let _ = keys.Add(k);
        }
        let vals = props
            .GetValues(PCWSTR(wobj.as_ptr()), &keys)
            .map_err(|e| map_wpd_err(&e, obj_id))?;
        let name = vals
            .GetStringValue(&WPD_OBJECT_NAME)
            .ok()
            .map(free_pwstr)
            .unwrap_or_default();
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
        let mtime = vals
            .GetStringValue(&WPD_OBJECT_DATE_MODIFIED)
            .ok()
            .map(free_pwstr)
            .map_or(0, |s| parse_wpd_date(&s));
        Ok((name, is_dir, size, mtime))
    }
}

fn copy_stream_to_file(
    content: &IPortableDeviceContent,
    obj_id: &str,
    dest: &Path,
    cancel: Option<&CancelToken>,
) -> Result<(), CoreError> {
    if let Some(p) = dest.parent() {
        let _ = fs::create_dir_all(p);
    }
    let wobj = to_wide_z(obj_id);
    let tmp = dest.with_extension("luna_tmp");
    let mut file = File::create(&tmp).map_err(|e| {
        CoreError::from_win32(e.raw_os_error().unwrap_or(0) as u32, &tmp.to_string_lossy())
    })?;
    // SAFETY: Streams resource bytes from WPD object `obj_id` into local temp file.
    unsafe {
        let res = content.Transfer().map_err(|e| map_wpd_err(&e, obj_id))?;
        let mut buf_sz = 0u32;
        let mut stream: Option<IStream> = None;
        res.GetStream(
            PCWSTR(wobj.as_ptr()),
            &WPD_RESOURCE_DEFAULT,
            0,
            &raw mut buf_sz,
            &raw mut stream,
        )
        .map_err(|e| map_wpd_err(&e, obj_id))?;
        let stream = stream.ok_or_else(|| CoreError::InvalidPath("Empty device stream".into()))?;
        let chunk_sz = buf_sz.clamp(64 * 1024, 512 * 1024) as usize;
        let mut buf = vec![0u8; chunk_sz];
        loop {
            if cancel.is_some_and(CancelToken::is_cancelled) {
                drop(file);
                let _ = fs::remove_file(&tmp);
                return Err(CoreError::InvalidPath("Cancelled".into()));
            }
            let mut read = 0u32;
            let hr = stream.Read(
                buf.as_mut_ptr().cast::<c_void>(),
                buf.len() as u32,
                Some(&raw mut read),
            );
            if hr.is_err() {
                drop(file);
                let _ = fs::remove_file(&tmp);
                return Err(map_wpd_err(&windows::core::Error::from(hr), obj_id));
            }
            if read == 0 {
                break;
            }
            file.write_all(&buf[..read as usize]).map_err(|e| {
                CoreError::from_win32(e.raw_os_error().unwrap_or(0) as u32, &tmp.to_string_lossy())
            })?;
        }
    }
    drop(file);
    fs::rename(&tmp, dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        CoreError::from_win32(
            e.raw_os_error().unwrap_or(0) as u32,
            &dest.to_string_lossy(),
        )
    })
}

/// Copies a device file into `%TEMP%\Luna\portable\...`, marks it read-only, and returns its path.
pub fn extract_readonly_temp(device_id: &str, segs: &[String]) -> Result<String, CoreError> {
    let _com = ComMta::enter();
    let (_dev, content) = open_device(device_id)?;
    // SAFETY: Resolves object id and extracts its default resource stream.
    let props = unsafe {
        content
            .Properties()
            .map_err(|e| map_wpd_err(&e, device_id))?
    };
    let obj_id = resolve_object_id(&content, &props, segs, None)?;
    let dest = temp_readonly_path(device_id, segs);
    if dest.exists() {
        let writable = to_wide_z(&dest.to_string_lossy());
        // SAFETY: Clears read-only bit before refreshing temp copy.
        let _ = unsafe { SetFileAttributesW(PCWSTR(writable.as_ptr()), Default::default()) };
    }
    copy_stream_to_file(&content, &obj_id, &dest, None)?;
    let out_str = dest.to_string_lossy().into_owned();
    let wide = to_wide_z(&out_str);
    // SAFETY: Marks temporary extracted device preview file as read-only.
    let _ = unsafe { SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_ATTRIBUTE_READONLY) };
    Ok(out_str)
}

#[allow(clippy::too_many_arguments)]
fn download_obj<F, P>(
    content: &IPortableDeviceContent,
    props: &IPortableDeviceProperties,
    obj_id: &str,
    dst_dir: &str,
    apply_all: &mut Option<ConflictChoice>,
    resolve: &mut F,
    progress: &mut P,
    done: &mut usize,
    total: usize,
    cancel: &CancelToken,
) -> Result<bool, CoreError>
where
    F: FnMut(&ConflictInfo) -> (ConflictChoice, bool),
    P: FnMut(MtpProgress),
{
    if cancel.is_cancelled() {
        return Ok(false);
    }
    let (name, is_dir, size, mtime) = obj_meta(props, obj_id)?;
    if name.is_empty() {
        return Ok(true);
    }
    let dst_path = join(dst_dir, &name);
    if is_dir {
        let _ = fs::create_dir_all(&dst_path);
        for cid in child_ids(content, obj_id, Some(cancel))? {
            if !download_obj(
                content, props, &cid, &dst_path, apply_all, resolve, progress, done, total, cancel,
            )? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    *done += 1;
    progress(MtpProgress {
        done: *done,
        total: total.max(*done),
        current: name.clone(),
    });
    let mut final_dst = Path::new(&dst_path).to_path_buf();
    if final_dst.exists() {
        let choice = match *apply_all {
            Some(c) => c,
            None => {
                let dm = fs::symlink_metadata(&final_dst).ok();
                let (dst_sz, dst_mt) = dm.map_or((0, 0), |m| {
                    let t = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs());
                    (m.len(), t)
                });
                let (c, all) = resolve(&ConflictInfo {
                    name: name.clone(),
                    src: obj_id.to_owned(),
                    dst: dst_path.clone(),
                    src_size: size,
                    src_mtime: mtime / 10_000_000,
                    dst_size: dst_sz,
                    dst_mtime: dst_mt,
                    no_recycle_bin: false,
                });
                if all && c != ConflictChoice::Cancel {
                    *apply_all = Some(c);
                }
                c
            }
        };
        match choice {
            ConflictChoice::Cancel => return Ok(false),
            ConflictChoice::Skip => return Ok(true),
            ConflictChoice::KeepBoth => {
                let unique = number_collision_name(Path::new(dst_dir), &name);
                final_dst = Path::new(dst_dir).join(unique);
            }
            ConflictChoice::Replace | ConflictChoice::ReplacePermanent => {
                let _ = perform_tracked(
                    &OpRequest {
                        kind: OpKind::Recycle,
                        sources: vec![dst_path],
                        dest: None,
                    },
                    None,
                    false,
                );
            }
        }
    }
    copy_stream_to_file(content, obj_id, &final_dst, Some(cancel))?;
    Ok(true)
}

/// Copies items from `device_id` (`items_segs`) into `dst_dir` with progress, cancel & conflict UI.
pub fn download_from_device<F, P>(
    device_id: &str,
    items_segs: &[Vec<String>],
    dst_dir: &str,
    mut resolve: F,
    mut progress: P,
    cancel: &CancelToken,
) -> Result<usize, CoreError>
where
    F: FnMut(&ConflictInfo) -> (ConflictChoice, bool),
    P: FnMut(MtpProgress),
{
    let _com = ComMta::enter();
    let (_dev, content) = open_device(device_id)?;
    // SAFETY: Acquires `IPortableDeviceProperties` on MTA worker.
    let props = unsafe {
        content
            .Properties()
            .map_err(|e| map_wpd_err(&e, device_id))?
    };
    let mut done = 0usize;
    let total = items_segs.len().max(1);
    let mut apply_all = None;
    for segs in items_segs {
        let obj_id = resolve_object_id(&content, &props, segs, Some(cancel))?;
        if !download_obj(
            &content,
            &props,
            &obj_id,
            dst_dir,
            &mut apply_all,
            &mut resolve,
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
