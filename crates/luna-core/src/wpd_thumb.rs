//! MTP/WPD thumbnail stream extraction and tests.

use std::ffi::c_void;

use crate::path::to_wide_z;
use crate::thumbs::Image;
use crate::wpd::{open_device, resolve_object_id, ComMta};
use crate::wpd_path::parse_mtp_path;
use windows::core::PCWSTR;
use windows::Win32::Devices::PortableDevices::WPD_RESOURCE_THUMBNAIL;
use windows::Win32::System::Com::IStream;

/// Fetches device-provided thumbnail stream for `::mtp\...` image/video items if available.
pub fn fetch_thumbnail_by_path(mtp_path: &str, px: u32) -> Option<Image> {
    let (dev_id, segs) = parse_mtp_path(mtp_path)?;
    if segs.is_empty() {
        return None;
    }
    let _com = ComMta::enter();
    let (_dev, content) = open_device(&dev_id).ok()?;
    // SAFETY: Queries `WPD_RESOURCE_THUMBNAIL` stream for the resolved object on MTA COM.
    let bytes = unsafe {
        let props = content.Properties().ok()?;
        let obj_id = resolve_object_id(&content, &props, &segs, None).ok()?;
        let resources = content.Transfer().ok()?;
        let mut buf_sz = 0u32;
        let mut stream: Option<IStream> = None;
        let wobj = to_wide_z(&obj_id);
        resources
            .GetStream(
                PCWSTR(wobj.as_ptr()),
                &WPD_RESOURCE_THUMBNAIL,
                0,
                &raw mut buf_sz,
                &raw mut stream,
            )
            .ok()?;
        let stream = stream?;
        read_stream_bytes(&stream, 4 * 1024 * 1024)?
    };
    let tmp = std::env::temp_dir().join(format!(
        "luna_wpd_th_{}_{}.jpg",
        std::process::id(),
        segs.last().map_or("th", String::as_str).len()
    ));
    std::fs::write(&tmp, bytes).ok()?;
    let decoded = crate::preview::load_image_box(&tmp.to_string_lossy(), px, px);
    let _ = std::fs::remove_file(&tmp);
    decoded.map(|(width, height, pixels)| Image {
        width,
        height,
        pixels,
    })
}

fn read_stream_bytes(stream: &IStream, cap: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let mut read = 0u32;
        // SAFETY: Reads into `chunk` buffer from a valid COM `IStream`.
        let hr = unsafe {
            stream.Read(
                chunk.as_mut_ptr().cast::<c_void>(),
                chunk.len() as u32,
                Some(&raw mut read),
            )
        };
        if hr.is_err() || read == 0 {
            break;
        }
        if out.len().saturating_add(read as usize) > cap {
            return None;
        }
        out.extend_from_slice(&chunk[..read as usize]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use crate::wpd::{list_devices, parse_wpd_date};

    #[test]
    fn parses_wpd_date_strings_and_device_enum_is_safe() {
        assert!(parse_wpd_date("2025/04/12:14:35:20.000") > 0);
        assert_eq!(parse_wpd_date(""), 0);
        let _ = list_devices();
    }
}
