//! Windows Shell / WIC thumbnail and icon decoding for [`crate::thumbs`].

use super::{Image, Want};
use crate::path::to_wide_z;
use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_ICONONLY,
    SIIGBF_THUMBNAILONLY,
};

/// Encodes cell pixel box `(w, h)` into a compact `px` key while preserving plain square `px`.
pub fn pack_box(w: u32, h: u32) -> u32 {
    let w = w.clamp(16, 2048);
    let h = h.clamp(16, 2048);
    if w == h {
        w
    } else {
        (w << 16) | h
    }
}

/// Decodes a `px` key back into `(max_w, max_h)`.
pub fn unpack_box(packed: u32) -> (u32, u32) {
    let hi = packed >> 16;
    if hi == 0 {
        (packed, packed)
    } else {
        (hi, packed & 0xFFFF)
    }
}

/// Asks the shell (or in-proc WIC for raster images under Low IL) for an image fitting `px` / packed box.
pub fn fetch(path: &str, px: u32, want: Want) -> Option<Image> {
    let (max_w, max_h) = unpack_box(px);
    fetch_box(path, max_w, max_h, want)
}

/// Asks the shell (or in-proc WIC) for an image scaled to fit within `max_w x max_h` pixels.
pub fn fetch_box(path: &str, max_w: u32, max_h: u32, want: Want) -> Option<Image> {
    let longest = max_w.max(max_h);
    if crate::wpd_path::is_mtp_path(path) {
        return (want == Want::Thumb)
            .then(|| crate::wpd::fetch_thumbnail_by_path(path, longest))
            .flatten();
    }
    if want == Want::Thumb {
        let ext = std::path::Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if crate::preview_psd::is_psd_ext(&ext) {
            if let Some((width, height, pixels)) =
                crate::preview_psd::load_psd_composite(path, longest)
            {
                return Some(Image {
                    width,
                    height,
                    pixels,
                });
            }
        }
        if let Some((width, height, pixels)) =
            crate::embedded_thumb::try_extract_preview(path, &ext, max_w, max_h)
        {
            return Some(Image {
                width,
                height,
                pixels,
            });
        }
        if matches!(ext.as_str(), "jpg" | "jpeg" | "jfif") {
            if let Some((width, height, pixels)) = crate::jpeg_dc::try_decode_dc(path, max_w, max_h)
            {
                return Some(Image {
                    width,
                    height,
                    pixels,
                });
            }
        }
        if crate::preview::kind_of(&ext) == crate::preview::Kind::Image {
            if let Some((width, height, pixels)) =
                crate::preview::load_image_box(path, max_w, max_h)
            {
                return Some(Image {
                    width,
                    height,
                    pixels,
                });
            }
        }
    }
    let wide = to_wide_z(path);
    let flags: SIIGBF = match want {
        Want::Thumb => SIIGBF_THUMBNAILONLY,
        Want::Icon => SIIGBF_ICONONLY,
    };
    let cx = i32::try_from(max_w.clamp(16, 1024)).ok()?;
    let cy = i32::try_from(max_h.clamp(16, 1024)).ok()?;
    // SAFETY: `wide` is NUL-terminated; COM is initialized on this thread.
    let hbmp = unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        factory.GetImage(SIZE { cx, cy }, flags).ok()?
    };
    let image = pixels_of(hbmp);
    // SAFETY: We own the bitmap the factory returned and delete it once.
    let _ = unsafe { DeleteObject(hbmp.into()) };
    image
}

/// Copies a 32-bit DIB section into premultiplied top-down BGRA.
fn pixels_of(hbmp: HBITMAP) -> Option<Image> {
    let mut bm = BITMAP::default();
    // SAFETY: `bm` is a correctly sized out struct for a bitmap handle.
    let got = unsafe {
        GetObjectW(
            hbmp.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut bm).cast()),
        )
    };
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight == 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    // SAFETY: A memory DC for GetDIBits; `pixels` holds `h` rows of `w * 4` bytes.
    let lines = unsafe {
        let dc = CreateCompatibleDC(None);
        let n = GetDIBits(
            dc,
            hbmp,
            0,
            h as u32,
            Some(pixels.as_mut_ptr().cast()),
            &raw mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        n
    };
    if lines == 0 {
        return None;
    }
    fix_alpha(&mut pixels);
    Some(Image {
        width: w as u32,
        height: h as u32,
        pixels,
    })
}

/// Shell bitmaps come opaque with alpha 0 (photos), premultiplied, or straight alpha (some
/// icons). Normalizes all three to premultiplied.
pub(super) fn fix_alpha(px: &mut [u8]) {
    if px.chunks_exact(4).all(|p| p[3] == 0) {
        px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        return;
    }
    let straight = px
        .chunks_exact(4)
        .any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3]);
    if straight {
        for p in px.chunks_exact_mut(4) {
            let a = u16::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u16::from(*c) * a + 127) / 255) as u8;
            }
        }
    }
}
