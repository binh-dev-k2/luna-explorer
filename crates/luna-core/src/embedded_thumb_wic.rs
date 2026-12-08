//! In-memory WIC image decoding and JPEG SOF/EXIF metadata helpers for embedded thumbnails.

use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapInterpolationModeLinear,
    WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

pub(crate) fn parse_jpeg_sof_dims(buf: &[u8]) -> Option<(u32, u32)> {
    if buf.get(0..2) != Some(&[0xFF, 0xD8]) {
        return None;
    }
    let mut pos = 2usize;
    while pos + 4 <= buf.len() {
        while pos < buf.len() && buf[pos] != 0xFF {
            pos += 1;
        }
        while pos < buf.len() && buf[pos] == 0xFF {
            pos += 1;
        }
        let m = *buf.get(pos)?;
        pos += 1;
        if m == 0xDA || m == 0xD9 {
            break;
        }
        if m == 0x00 || (0xD0..=0xD8).contains(&m) {
            continue;
        }
        let slen = usize::from(u16::from_be_bytes([*buf.get(pos)?, *buf.get(pos + 1)?]));
        if slen < 2 {
            break;
        }
        if matches!(m, 0xC0..=0xC2) && slen >= 7 {
            let h = u32::from(u16::from_be_bytes([*buf.get(pos + 3)?, *buf.get(pos + 4)?]));
            let w = u32::from(u16::from_be_bytes([*buf.get(pos + 5)?, *buf.get(pos + 6)?]));
            return (w > 0 && h > 0).then_some((w, h));
        }
        pos = pos.checked_add(slen)?;
    }
    None
}

pub(crate) fn find_jpeg_exif_orient(buf: &[u8]) -> Option<u8> {
    if buf.get(0..2) != Some(&[0xFF, 0xD8]) {
        return None;
    }
    let mut pos = 2usize;
    while pos + 4 <= buf.len() {
        while pos < buf.len() && buf[pos] != 0xFF {
            pos += 1;
        }
        while pos < buf.len() && buf[pos] == 0xFF {
            pos += 1;
        }
        let m = *buf.get(pos)?;
        pos += 1;
        if m == 0xDA || m == 0xD9 {
            break;
        }
        if m == 0x00 || (0xD0..=0xD8).contains(&m) {
            continue;
        }
        let slen = usize::from(u16::from_be_bytes([*buf.get(pos)?, *buf.get(pos + 1)?]));
        let end = pos.checked_add(slen)?;
        let seg = buf.get(pos + 2..end)?;
        if m == 0xE1 && seg.starts_with(b"Exif\0\0") {
            return crate::jpeg_dc::parse_exif_orientation(&seg[6..]);
        }
        pos = end;
    }
    None
}

/// Decodes encoded image bytes via in-memory WIC stream, scaled to fit `max_w x max_h`.
pub fn decode_bytes_box(bytes: &[u8], max_w: u32, max_h: u32) -> Option<(u32, u32, Vec<u8>)> {
    // SAFETY: Caller has initialized COM on this worker thread; slice stays alive for the decoder lifetime.
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = wic.CreateStream().ok()?;
        let slice = std::slice::from_raw_parts(bytes.as_ptr(), bytes.len());
        stream.InitializeFromMemory(slice).ok()?;
        let decoder = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&raw mut w, &raw mut h).ok()?;
        let (tw, th) = crate::preview::fit_box(w, h, max_w, max_h);
        let interp = if max_w.max(max_h) <= 256 {
            WICBitmapInterpolationModeLinear
        } else {
            WICBitmapInterpolationModeFant
        };
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, tw, th, interp).ok()?;
        let converter = wic.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeMedianCut,
            )
            .ok()?;
        let stride = tw * 4;
        let mut pixels = vec![0u8; (stride * th) as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut pixels)
            .ok()?;
        Some((tw, th, pixels))
    }
}

pub(crate) fn parse_tiff_hdr(b: &[u8]) -> Option<(bool, usize)> {
    if b.len() < 8 {
        return None;
    }
    let le = match &b[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let magic = read_u16(b, 2, le)?;
    if magic != 42 && magic != 0x4F52 {
        return None;
    }
    let off = usize::try_from(read_u32(b, 4, le)?).ok()?;
    Some((le, off))
}

pub(crate) fn read_u16(b: &[u8], off: usize, le: bool) -> Option<u16> {
    let arr: [u8; 2] = b.get(off..off + 2)?.try_into().ok()?;
    Some(if le {
        u16::from_le_bytes(arr)
    } else {
        u16::from_be_bytes(arr)
    })
}

pub(crate) fn read_u32(b: &[u8], off: usize, le: bool) -> Option<u32> {
    let arr: [u8; 4] = b.get(off..off + 4)?.try_into().ok()?;
    Some(if le {
        u32::from_le_bytes(arr)
    } else {
        u32::from_be_bytes(arr)
    })
}

pub(crate) fn val_u16(b: &[u8], off: usize, le: bool) -> u32 {
    u32::from(read_u16(b, off, le).unwrap_or(0))
}
