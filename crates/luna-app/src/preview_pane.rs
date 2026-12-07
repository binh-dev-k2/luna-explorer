//! Preview pane painting: image (fit to width), text head, or a large icon, followed by file
//! details. Pixels come from `luna_core::preview` (decoded off the UI thread).

use crate::icons::IconCache;
use luna_core::preview::Preview;
use luna_core::{format, FileEntry};
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

pub const PANE_DIP: f32 = 320.0;
/// Images are decoded to fit this many pixels on the longer side.
pub const DECODE_PX: u32 = 720;
const PAD_DIP: f32 = 20.0;

pub struct PaneInfo<'a> {
    pub entry: Option<&'a FileEntry>,
    pub preview: &'a Preview,
    pub is_network: bool,
    pub close_hot: bool,
}

/// Top-right close button bounds `(x0, y0, x1, y1)` inside the preview pane surface.
pub fn close_rect(w: f32, s: f32) -> (f32, f32, f32, f32) {
    let size = 26.0 * s;
    let margin = 8.0 * s;
    (w - margin - size, margin, w - margin, margin + size)
}

/// True when `(x, y)` in preview-pane coordinates hits the top-right close button.
pub fn close_hit(x: f32, y: f32, w: f32, s: f32) -> bool {
    if w < 44.0 * s {
        return false;
    }
    let (x0, y0, x1, y1) = close_rect(w, s);
    x >= x0 && x < x1 && y >= y0 && y < y1
}

fn draw_pixels(
    p: &mut Painter,
    width: u32,
    height: u32,
    pixels: &[u8],
    area: (f32, f32, f32, f32),
) {
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
        colorContext: std::mem::ManuallyDrop::new(None),
    };
    let size = D2D_SIZE_U { width, height };
    // SAFETY: `pixels` holds `height` rows of `width * 4` bytes and outlives the call.
    let Ok(bmp) = (unsafe {
        p.dc.CreateBitmap(
            size,
            Some(pixels.as_ptr().cast()),
            width * 4,
            &raw const props,
        )
    }) else {
        return;
    };
    let (ax0, ay0, ax1, ay1) = area;
    let scale = ((ax1 - ax0) / width as f32)
        .min((ay1 - ay0) / height as f32)
        .min(p.scale.max(1.0));
    let (w, h) = (width as f32 * scale, height as f32 * scale);
    let x = ax0 + (ax1 - ax0 - w) / 2.0;
    let dest = px_rect(x, ay0, x + w, ay0 + h);
    // SAFETY: Bitmap created on this context; `dest` is a local.
    unsafe {
        p.dc.DrawBitmap(
            &bmp,
            Some(&raw const dest),
            1.0,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            None,
            None,
        )
    };
}

fn details(e: &FileEntry, preview: &Preview) -> Vec<(&'static str, String)> {
    let mut rows = vec![("Type", format::type_label(e))];
    if !e.is_dir {
        rows.push(("Size", format::size(e)));
    } else if let Preview::Folder {
        bytes,
        files,
        folders,
        done,
    } = *preview
    {
        let size = format::bytes(bytes);
        let size = if done {
            size
        } else {
            format!("{size}\u{2026}")
        };
        rows.push(("Size", size));
        rows.push(("Contains", crate::i18n::contains(files, folders)));
    } else {
        rows.push(("Size", crate::i18n::counting()));
    }
    rows.push(("Modified", format::filetime(e.modified)));
    rows
}

pub fn paint(p: &mut Painter, icons: &IconCache, info: &PaneInfo, w: f32, h: f32) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    p.fill(px_rect(0.0, 0.0, w, h), pal.surface);
    p.fill(px_rect(0.0, 0.0, 1.0, h), pal.divider);
    let pad = PAD_DIP * s;
    let (cx0, cy0, cx1, cy1) = close_rect(w, s);
    if w >= 44.0 * s {
        if info.close_hot {
            p.fill_round(px_rect(cx0, cy0, cx1, cy1), 4.0 * s, pal.card_hover);
        }
        p.text(
            "\u{E711}",
            &fonts.icons,
            px_rect(cx0, cy0, cx1, cy1),
            if info.close_hot {
                pal.text
            } else {
                pal.text_muted
            },
        );
    }
    let Some(e) = info.entry else {
        p.text(
            "Select a file to preview",
            &fonts.body,
            px_rect(pad, pad, (w - 42.0 * s).max(pad), pad + 24.0 * s),
            pal.text_muted,
        );
        return;
    };
    let media_top = (PAD_DIP + 16.0) * s;
    let media_bottom = (h * 0.55).max(160.0 * s);
    let area = (pad, media_top, w - pad, media_bottom);
    match info.preview {
        Preview::Image {
            width,
            height,
            pixels,
        } => draw_pixels(p, *width, *height, pixels, area),
        Preview::Text(text) => {
            p.fill_round(
                px_rect(
                    area.0 - 8.0 * s,
                    area.1 - 6.0 * s,
                    area.2 + 8.0 * s,
                    area.3 + 6.0 * s,
                ),
                8.0 * s,
                pal.card,
            );
            let mono_font = match crate::display::opts().preview_text_size {
                crate::display::TextSize::Small => &fonts.mono_sm,
                crate::display::TextSize::Medium => &fonts.mono,
                crate::display::TextSize::Large => &fonts.mono_lg,
            };
            p.text_raw(
                text,
                mono_font,
                px_rect(area.0, area.1, area.2, area.3),
                pal.text,
            );
        }
        Preview::None | Preview::Folder { .. } => {
            let icon = 96.0 * s;
            let x = (w - icon) / 2.0;
            let y = pad + (media_bottom - pad - icon) / 2.0;
            if info.is_network {
                let glyph = if e.is_dir { "\u{E8CE}" } else { "\u{E968}" };
                crate::paint::paint_glyph(p, px_rect(x, y, x + icon, y + icon), glyph, pal.accent);
            } else if let Some(bmp) = icons.get_large(p.dc, e) {
                let dest = px_rect(x, y, x + icon, y + icon);
                // SAFETY: Bitmap created on this context's device; `dest` is a local.
                unsafe {
                    p.dc.DrawBitmap(
                        &bmp,
                        Some(&raw const dest),
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        None,
                        None,
                    )
                };
            }
        }
    }
    let mut y = media_bottom + 18.0 * s;
    p.text_raw(
        &e.name,
        &fonts.caption,
        px_rect(pad, y, w - pad, y + 40.0 * s),
        pal.text,
    );
    y += 48.0 * s;
    let rows = if info.is_network {
        let kind = if e.is_dir {
            "Network share"
        } else {
            "Network device"
        };
        vec![("Type", kind.to_owned())]
    } else {
        details(e, info.preview)
    };
    for (label, value) in rows {
        p.text(
            label,
            &fonts.header,
            px_rect(pad, y, pad + 90.0 * s, y + 22.0 * s),
            pal.text_muted,
        );
        p.text(
            &value,
            &fonts.body,
            px_rect(pad + 90.0 * s, y, w - pad, y + 22.0 * s),
            pal.text,
        );
        y += 26.0 * s;
    }
}

#[cfg(test)]
mod tests {
    use super::details;
    use luna_core::preview::Preview;
    use luna_core::FileEntry;

    #[test]
    fn folder_details_show_the_counted_size() {
        let f = FileEntry {
            name: "a.txt".into(),
            is_dir: false,
            size: 10,
            modified: 0,
            created: 0,
            attrs: 0,
        };
        assert_eq!(details(&f, &Preview::None).len(), 3);
        let d = FileEntry { is_dir: true, ..f };
        let rows = details(&d, &Preview::None);
        assert_eq!(rows[0].1, "File folder");
        assert_eq!(rows[1], ("Size", "Calculating\u{2026}".to_owned()));
        let counted = Preview::Folder {
            bytes: 2048,
            files: 3,
            folders: 1,
            done: true,
        };
        let rows = details(&d, &counted);
        assert_eq!(rows[1], ("Size", "2.0 KB".to_owned()));
        assert_eq!(rows[2], ("Contains", "3 files, 1 folder".to_owned()));
    }

    #[test]
    fn close_button_hits_top_right_corner() {
        assert!(super::close_hit(245.0, 18.0, 260.0, 1.0));
        assert!(!super::close_hit(200.0, 18.0, 260.0, 1.0));
        assert!(!super::close_hit(245.0, 60.0, 260.0, 1.0));
    }
}
