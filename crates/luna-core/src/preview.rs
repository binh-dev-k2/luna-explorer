//! Preview content for the preview pane: images decoded with WIC (scaled to fit) and the head
//! of text files. Runs on a COM worker thread, never on the UI thread.
//!
//! This reads file contents in-process for now; the plan moves decoding into a sandboxed
//! helper process later.

use std::io::Read;

use crate::path::to_wide_z;
use windows::core::PCWSTR;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapInterpolationModeLinear,
    WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// Text previews read at most this many bytes.
pub const TEXT_LIMIT: usize = 2 * 1024 * 1024;
/// Images larger than this on disk are not decoded.
pub const IMAGE_FILE_LIMIT: u64 = 64 * 1024 * 1024;

const IMAGE_EXTS: [&str; 10] = [
    "png", "jpg", "jpeg", "jfif", "gif", "bmp", "tif", "tiff", "ico", "webp",
];
const TEXT_EXTS: [&str; 31] = [
    "txt", "md", "markdown", "log", "ini", "cfg", "conf", "json", "toml", "yaml", "yml", "xml",
    "csv", "rs", "js", "ts", "tsx", "jsx", "py", "php", "java", "c", "h", "cpp", "cs", "go",
    "html", "css", "sql", "sh", "ps1",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Preview {
    /// Premultiplied BGRA pixels, `width * 4` bytes per row.
    Image {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    },
    Text(String),
    PartialText {
        text: String,
        total_bytes: u64,
    },
    Markdown(crate::preview_md::MarkdownDoc),
    Font(crate::preview_font::FontPreview),
    Hex(crate::preview_hex::HexPreview),
    Signed(crate::preview_sign::ExeSafetyInfo),
    Zip(crate::preview_zip::ZipPreview),
    Audio(crate::preview_media::AudioMeta),
    Video {
        path: String,
    },
    /// A folder's recursive size, while counting (`done == false`) and when finished.
    Folder {
        bytes: u64,
        files: u64,
        folders: u64,
        done: bool,
    },
    /// Nothing to show beyond file details.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    Text,
    Other,
}

/// What kind of preview an extension (lowercase) gets.
pub fn kind_of(ext: &str) -> Kind {
    if IMAGE_EXTS.contains(&ext) {
        Kind::Image
    } else if TEXT_EXTS.contains(&ext) {
        Kind::Text
    } else {
        Kind::Other
    }
}

/// Loads a preview for `path`, scaling images to fit within `max_px` on the longer side.
/// Failures degrade to [`Preview::None`] (the pane then shows file details only).
pub fn load(path: &str, ext: &str, max_px: u32) -> Preview {
    load_with_options(path, ext, max_px, true, true)
}

/// Loads rich preview content supporting Video/Audio, Font, Hex, Signatures, Markdown, ZIP, PSD, Image, Text.
pub fn load_rich(
    path: &str,
    ext: &str,
    max_px: u32,
    pretty: bool,
    markdown: bool,
    force_hex: bool,
) -> Preview {
    let ext_low = ext.to_ascii_lowercase();
    if force_hex {
        return crate::preview_hex::load_hex_preview(path, 64).map_or(Preview::None, Preview::Hex);
    }
    if let Some(mk) = crate::preview_media::media_kind(&ext_low) {
        return match mk {
            crate::preview_media::MediaKind::Video => Preview::Video {
                path: path.to_owned(),
            },
            crate::preview_media::MediaKind::Audio => {
                Preview::Audio(crate::preview_media::load_audio_meta(path, max_px.min(360)))
            }
        };
    }
    if crate::preview_font::is_font_ext(&ext_low) {
        if let Some(fp) = crate::preview_font::load_font_preview(path) {
            return Preview::Font(fp);
        }
    }
    if crate::preview_sign::is_sign_ext(&ext_low) {
        if let Some(sig) = crate::preview_sign::inspect_executable(path) {
            return Preview::Signed(sig);
        }
    }
    if markdown && matches!(ext_low.as_str(), "md" | "markdown") {
        if let Some(doc) = crate::preview_md::load_markdown_file(path) {
            return Preview::Markdown(doc);
        }
    }
    if crate::preview_zip::is_zip_preview_ext(&ext_low) {
        if let Ok(zp) = crate::preview_zip::load_zip_preview(path) {
            return Preview::Zip(zp);
        }
    }
    if crate::preview_psd::is_psd_ext(&ext_low) {
        if let Some((width, height, pixels)) = crate::preview_psd::load_psd_composite(path, max_px)
        {
            return Preview::Image {
                width,
                height,
                pixels,
            };
        }
    }
    match kind_of(&ext_low) {
        Kind::Image => load_image(path, max_px)
            .or_else(|| shell_image(path, max_px))
            .or_else(|| crate::preview_hex::load_hex_preview(path, 64).map(Preview::Hex))
            .unwrap_or(Preview::None),
        Kind::Text => load_text_rich(path, &ext_low, pretty, markdown)
            .or_else(|| crate::preview_hex::load_hex_preview(path, 64).map(Preview::Hex))
            .unwrap_or(Preview::None),
        Kind::Other => shell_image(path, max_px)
            .or_else(|| crate::preview_hex::load_hex_preview(path, 64).map(Preview::Hex))
            .unwrap_or(Preview::None),
    }
}

/// Loads a preview for `path` with optional JSON/XML pretty-printing and Markdown formatting.
pub fn load_with_options(
    path: &str,
    ext: &str,
    max_px: u32,
    pretty: bool,
    markdown: bool,
) -> Preview {
    match kind_of(ext) {
        // Formats WIC can't read (HEIC without the codec, RAW…) still get the shell's image.
        Kind::Image => load_image(path, max_px)
            .or_else(|| shell_image(path, max_px))
            .unwrap_or(Preview::None),
        Kind::Text => load_text(path, ext, pretty, markdown).unwrap_or(Preview::None),
        // Videos, PDFs, documents…: whatever the shell's thumbnail handler can draw.
        Kind::Other => shell_image(path, max_px).unwrap_or(Preview::None),
    }
}

/// The shell's thumbnail (first frame, first page…) at up to `max_px`.
fn shell_image(path: &str, max_px: u32) -> Option<Preview> {
    let img = crate::thumbs::fetch(path, max_px, crate::thumbs::Want::Thumb)?;
    Some(Preview::Image {
        width: img.width,
        height: img.height,
        pixels: img.pixels,
    })
}

fn load_text_rich(path: &str, ext: &str, pretty: bool, markdown: bool) -> Option<Preview> {
    let f = std::fs::File::open(path).ok()?;
    let total_bytes = f.metadata().ok()?.len();
    let mut buf = Vec::with_capacity(total_bytes.min(TEXT_LIMIT as u64) as usize);
    f.take(TEXT_LIMIT as u64).read_to_end(&mut buf).ok()?;
    if buf.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(&buf)
        .replace("\r\n", "\n")
        .replace('\t', "    ");
    let formatted = crate::preview_fmt::format_text_preview(ext, &text, pretty, markdown);
    if total_bytes > TEXT_LIMIT as u64 {
        Some(Preview::PartialText {
            text: formatted,
            total_bytes,
        })
    } else {
        Some(Preview::Text(formatted))
    }
}

fn load_text(path: &str, ext: &str, pretty: bool, markdown: bool) -> Option<Preview> {
    let mut buf = Vec::with_capacity(TEXT_LIMIT);
    std::fs::File::open(path)
        .ok()?
        .take(TEXT_LIMIT as u64)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.contains(&0) {
        return None; // binary content
    }
    let text = String::from_utf8_lossy(&buf)
        .replace("\r\n", "\n")
        .replace('\t', "    ");
    let formatted = crate::preview_fmt::format_text_preview(ext, &text, pretty, markdown);
    Some(Preview::Text(formatted))
}

/// Size that fits `(w, h)` inside a `(max_w, max_h)` box, never upscaling.
pub fn fit_box(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if w <= max_w && h <= max_h {
        return (w.max(1), h.max(1));
    }
    let mw = max_w.max(1);
    let mh = max_h.max(1);
    let scale = (f64::from(mw) / f64::from(w.max(1))).min(f64::from(mh) / f64::from(h.max(1)));
    (
        ((f64::from(w) * scale).round() as u32).clamp(1, mw),
        ((f64::from(h) * scale).round() as u32).clamp(1, mh),
    )
}

/// Size that fits `(w, h)` inside a `max` square, never upscaling.
pub fn fit(w: u32, h: u32, max: u32) -> (u32, u32) {
    fit_box(w, h, max, max)
}

fn load_image(path: &str, max_px: u32) -> Option<Preview> {
    let (width, height, pixels) = load_image_box(path, max_px, max_px)?;
    Some(Preview::Image {
        width,
        height,
        pixels,
    })
}

/// Decodes an image file via in-proc WIC scaled to fit `max_w x max_h` (works inside Low IL sandbox).
pub(crate) fn load_image_box(path: &str, max_w: u32, max_h: u32) -> Option<(u32, u32, Vec<u8>)> {
    if std::fs::metadata(path).ok()?.len() > IMAGE_FILE_LIMIT {
        return None;
    }
    let wide = to_wide_z(path);
    // SAFETY: In-proc WIC on a COM-initialized thread; all buffers are local and sized from
    // the scaler's output dimensions.
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&raw mut w, &raw mut h).ok()?;
        let (tw, th) = fit_box(w, h, max_w, max_h);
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

#[cfg(test)]
mod tests {
    use super::{fit, kind_of, load, Kind, Preview};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    /// Minimal 2x1 24-bit BMP (red, blue).
    fn tiny_bmp() -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"BM");
        b.extend_from_slice(&62u32.to_le_bytes()); // file size
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&54u32.to_le_bytes()); // pixel offset
        b.extend_from_slice(&40u32.to_le_bytes()); // header size
        b.extend_from_slice(&2i32.to_le_bytes());
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&24u16.to_le_bytes());
        b.extend_from_slice(&[0u8; 24]);
        b.extend_from_slice(&[0, 0, 255, 255, 0, 0, 0, 0]); // BGR red, BGR blue, padding
        b
    }

    #[test]
    fn classifies_and_fits() {
        assert_eq!(kind_of("png"), Kind::Image);
        assert_eq!(kind_of("rs"), Kind::Text);
        assert_eq!(kind_of("exe"), Kind::Other);
        assert_eq!(fit(4000, 2000, 1000), (1000, 500));
        assert_eq!(fit(300, 200, 1000), (300, 200));
    }

    #[test]
    fn loads_images_text_and_rejects_binary() {
        // SAFETY: Test thread initializes its own STA.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let dir = tempfile::tempdir().unwrap();
        let bmp = dir.path().join("a.bmp");
        std::fs::write(&bmp, tiny_bmp()).unwrap();
        match load(bmp.to_str().unwrap(), "bmp", 512) {
            Preview::Image {
                width,
                height,
                pixels,
            } => {
                assert_eq!((width, height, pixels.len()), (2, 1, 8));
                assert_eq!(
                    &pixels[0..4],
                    &[0, 0, 255, 255],
                    "first pixel is opaque red (BGRA)"
                );
            }
            other => panic!("expected image, got {other:?}"),
        }
        let txt = dir.path().join("a.txt");
        std::fs::write(&txt, "line1\r\n\tline2").unwrap();
        assert_eq!(
            load(txt.to_str().unwrap(), "txt", 512),
            Preview::Text("line1\n    line2".into())
        );
        let bin = dir.path().join("b.txt");
        std::fs::write(&bin, [0u8, 1, 2]).unwrap();
        assert_eq!(load(bin.to_str().unwrap(), "txt", 512), Preview::None);
    }
}
