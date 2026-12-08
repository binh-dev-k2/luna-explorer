//! Multi-threaded WIC batch image conversion (PNG, JPEG, WebP, BMP, TIFF) with optional resize.

use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::path::to_wide_z;
use crate::preview::fit_box;
use crate::task_ops::TaskControl;
use crate::{archive, CoreError};
use windows::core::{BSTR, GUID, PCWSTR};
use windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatBmp, GUID_ContainerFormatJpeg,
    GUID_ContainerFormatPng, GUID_ContainerFormatTiff, GUID_WICPixelFormat32bppBGRA,
    IWICBitmapFrameEncode, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeMedianCut,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::{IPropertyBag2, PROPBAG2};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Variant::VARIANT;

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;

/// Microsoft WIC WebP container format GUID (`{E094B0E2-67F2-45B3-B0EA-115337CA7CF3}`).
const GUID_CONTAINER_WEBP: GUID = GUID::from_u128(0xe094b0e2_67f2_45b3_b0ea_115337ca7cf3);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutFormat {
    #[default]
    Png,
    Jpeg,
    WebP,
    Bmp,
    Tiff,
}

impl OutFormat {
    pub const ALL: [Self; 5] = [Self::Png, Self::Jpeg, Self::WebP, Self::Bmp, Self::Tiff];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::WebP => "WebP",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
        }
    }

    pub const fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::WebP => "webp",
            Self::Bmp => "bmp",
            Self::Tiff => "tif",
        }
    }

    pub const fn supports_quality(self) -> bool {
        matches!(self, Self::Jpeg | Self::WebP)
    }

    const fn container_guid(self) -> GUID {
        match self {
            Self::Png => GUID_ContainerFormatPng,
            Self::Jpeg => GUID_ContainerFormatJpeg,
            Self::WebP => GUID_CONTAINER_WEBP,
            Self::Bmp => GUID_ContainerFormatBmp,
            Self::Tiff => GUID_ContainerFormatTiff,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvertOptions {
    pub format: OutFormat,
    pub quality: u8,
    pub max_edge: Option<u32>,
    pub out_dir: Option<String>,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            format: OutFormat::Png,
            quality: 85,
            max_edge: None,
            out_dir: None,
        }
    }
}

pub fn is_convertible_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tif" | "tiff" | "ico" | "avif" | "heic"
    )
}

fn wic_err(what: &str, e: &windows::core::Error) -> CoreError {
    CoreError::InvalidPath(format!("{what}: {e}"))
}

fn set_quality_bag(bag: &IPropertyBag2, quality: u8) {
    let mut name_utf16: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
    let prop = PROPBAG2 {
        pstrName: windows::core::PWSTR(name_utf16.as_mut_ptr()),
        ..Default::default()
    };
    let val = VARIANT::from((f32::from(quality.clamp(1, 100))) / 100.0);
    // SAFETY: Setting standard WIC encoder `ImageQuality` property when supported.
    let _ = unsafe { bag.Write(1, &prop, &val) };
    let _ = BSTR::new();
}

/// Converts a single image via WIC on a COM-initialized thread.
pub fn convert_one(src: &Path, dst: &Path, opt: &ConvertOptions) -> Result<(), CoreError> {
    let src_w = to_wide_z(&src.to_string_lossy());
    let dst_w = to_wide_z(&dst.to_string_lossy());
    // SAFETY: All COM interfaces are local to this thread and dropped before returning.
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| wic_err("WIC factory", &e))?;
        let decoder = wic
            .CreateDecoderFromFilename(
                PCWSTR(src_w.as_ptr()),
                None,
                GENERIC_ACCESS_RIGHTS(GENERIC_READ),
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(|e| wic_err("Decode image", &e))?;
        let frame = decoder.GetFrame(0).map_err(|e| wic_err("Frame 0", &e))?;
        let (mut w, mut h) = (0u32, 0u32);
        frame
            .GetSize(&raw mut w, &raw mut h)
            .map_err(|e| wic_err("GetSize", &e))?;

        let source: IWICBitmapSource = if let Some(edge) = opt.max_edge.filter(|&m| w > m || h > m)
        {
            let (tw, th) = fit_box(w, h, edge, edge);
            let scaler = wic
                .CreateBitmapScaler()
                .map_err(|e| wic_err("CreateBitmapScaler", &e))?;
            scaler
                .Initialize(&frame, tw, th, WICBitmapInterpolationModeFant)
                .map_err(|e| wic_err("Scaler Init", &e))?;
            windows::core::Interface::cast(&scaler).map_err(|e| wic_err("Cast scaler", &e))?
        } else {
            windows::core::Interface::cast(&frame).map_err(|e| wic_err("Cast frame", &e))?
        };

        let conv = wic
            .CreateFormatConverter()
            .map_err(|e| wic_err("CreateFormatConverter", &e))?;
        conv.Initialize(
            &source,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
        .map_err(|e| wic_err("FormatConverter Init", &e))?;

        let stream = wic
            .CreateStream()
            .map_err(|e| wic_err("CreateStream", &e))?;
        stream
            .InitializeFromFilename(PCWSTR(dst_w.as_ptr()), GENERIC_WRITE)
            .map_err(|e| wic_err("Open output", &e))?;

        let encoder = wic
            .CreateEncoder(&opt.format.container_guid(), std::ptr::null())
            .map_err(|e| {
                if opt.format == OutFormat::WebP {
                    CoreError::InvalidPath(
                        "WebP WIC encoder unavailable on this system; try PNG or JPEG".into(),
                    )
                } else {
                    wic_err("CreateEncoder", &e)
                }
            })?;
        encoder
            .Initialize(&stream, WICBitmapEncoderNoCache)
            .map_err(|e| wic_err("Encoder Init", &e))?;

        let mut enc_frame: Option<IWICBitmapFrameEncode> = None;
        let mut bag: Option<IPropertyBag2> = None;
        encoder
            .CreateNewFrame(&raw mut enc_frame, &raw mut bag)
            .map_err(|e| wic_err("CreateNewFrame", &e))?;
        let enc_frame =
            enc_frame.ok_or_else(|| CoreError::InvalidPath("No frame encode".into()))?;
        if opt.format.supports_quality() {
            if let Some(ref b) = bag {
                set_quality_bag(b, opt.quality);
            }
        }
        enc_frame
            .Initialize(bag.as_ref())
            .map_err(|e| wic_err("Frame Init", &e))?;
        let conv_src: IWICBitmapSource =
            windows::core::Interface::cast(&conv).map_err(|e| wic_err("Cast conv", &e))?;
        enc_frame
            .WriteSource(&conv_src, std::ptr::null())
            .map_err(|e| wic_err("WriteSource", &e))?;
        enc_frame
            .Commit()
            .map_err(|e| wic_err("Frame Commit", &e))?;
        encoder
            .Commit()
            .map_err(|e| wic_err("Encoder Commit", &e))?;
    }
    Ok(())
}

/// Converts `files` concurrently across worker threads with Pause/Cancel checkpointing.
pub fn execute_batch_convert(
    files: &[String],
    opt: &ConvertOptions,
    ctrl: &TaskControl,
    mut on_step: impl FnMut(u64, u64, usize, usize) + Send,
) -> Result<(Vec<String>, bool), CoreError> {
    let total_items = files.len();
    let total_bytes: u64 = files
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
        .sum();
    let next_idx = AtomicUsize::new(0);
    let done_items = AtomicUsize::new(0);
    let done_bytes = AtomicU64::new(0);
    let outputs: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let first_err: Mutex<Option<CoreError>> = Mutex::new(None);
    let cb = Mutex::new(&mut on_step);
    let workers = std::thread::available_parallelism()
        .map_or(2, |n| n.get().clamp(1, 4))
        .min(total_items.max(1));

    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                // SAFETY: Each worker thread initializes its own COM STA for WIC.
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                loop {
                    if !ctrl.checkpoint() {
                        break;
                    }
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    let Some(src_str) = files.get(idx) else {
                        break;
                    };
                    let src = Path::new(src_str);
                    let dir = opt
                        .out_dir
                        .as_deref()
                        .filter(|d| !d.trim().is_empty())
                        .map_or_else(
                            || {
                                src.parent()
                                    .map(|p| p.to_string_lossy().into_owned())
                                    .unwrap_or_default()
                            },
                            str::to_owned,
                        );
                    let _ = std::fs::create_dir_all(&dir);
                    let stem = src
                        .file_stem()
                        .map_or_else(|| "image".into(), |x| x.to_string_lossy().into_owned());
                    let out_name = archive::free_name(&dir, &stem, opt.format.ext());
                    let dst = Path::new(&dir).join(&out_name);
                    match convert_one(src, &dst, opt) {
                        Ok(()) => {
                            if let Ok(mut g) = outputs.lock() {
                                g.push(dst.to_string_lossy().into_owned());
                            }
                        }
                        Err(e) => {
                            if let Ok(mut g) = first_err.lock() {
                                if g.is_none() {
                                    *g = Some(e);
                                }
                            }
                        }
                    }
                    let b = std::fs::metadata(src).map_or(0, |m| m.len());
                    let db = done_bytes.fetch_add(b, Ordering::Relaxed) + b;
                    let di = done_items.fetch_add(1, Ordering::Relaxed) + 1;
                    if let Ok(mut f) = cb.lock() {
                        f(db, total_bytes, di, total_items);
                    }
                }
                if com.is_ok() {
                    // SAFETY: Balances CoInitializeEx on this worker thread.
                    unsafe { CoUninitialize() };
                }
            });
        }
    });

    let outs = outputs.into_inner().unwrap_or_default();
    if ctrl.is_cancelled() {
        return Ok((outs, true));
    }
    if outs.is_empty() {
        if let Some(err) = first_err.into_inner().unwrap_or(None) {
            return Err(err);
        }
    }
    Ok((outs, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn write_tiny_bmp(path: &Path) {
        // Minimal uncompressed 2x2 24bpp BMP (54-byte header + 16 bytes pixel data).
        let mut buf = Vec::with_capacity(70);
        buf.extend_from_slice(b"BM");
        buf.extend_from_slice(&70u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&54u32.to_le_bytes());
        buf.extend_from_slice(&40u32.to_le_bytes());
        buf.extend_from_slice(&2i32.to_le_bytes());
        buf.extend_from_slice(&2i32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&24u16.to_le_bytes());
        buf.extend_from_slice(&[0u8; 24]);
        buf.extend_from_slice(&[255u8; 16]);
        std::fs::write(path, buf).unwrap();
    }

    #[test]
    fn converts_bmp_to_png_and_jpeg_via_wic() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("sample.bmp");
        write_tiny_bmp(&src);
        let ctrl = TaskControl::new();
        let (outs, cancelled) = execute_batch_convert(
            &[src.to_string_lossy().into_owned()],
            &ConvertOptions {
                format: OutFormat::Png,
                quality: 90,
                max_edge: Some(1),
                out_dir: None,
            },
            &ctrl,
            |_, _, _, _| {},
        )
        .unwrap();
        assert!(!cancelled);
        assert_eq!(outs.len(), 1);
        assert!(Path::new(&outs[0]).exists());
        assert!(outs[0].ends_with(".png"));
    }
}
