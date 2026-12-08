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

pub const PANE_DIP: f32 = 340.0;
/// Images are decoded to fit this many pixels on the longer side.
pub const DECODE_PX: u32 = 720;
const PAD_DIP: f32 = 16.0;

pub struct PaneInfo<'a> {
    pub entry: Option<&'a FileEntry>,
    pub preview: &'a Preview,
    pub is_network: bool,
    pub close_hot: bool,
    pub ui: &'a mut crate::preview_ui_state::PreviewUiState,
    pub player: Option<&'a crate::preview_media_ctl::MediaPlayer>,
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

pub fn draw_pixels(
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

pub fn paint(
    p: &mut Painter,
    icons: Option<&IconCache>,
    info: &mut PaneInfo,
    w: f32,
    h: f32,
) -> Option<luna_render::RectF> {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    info.ui.hits.clear();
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
        return None;
    };
    if !e.is_dir && !info.is_network && w >= 160.0 * s {
        let hex_rc = px_rect(cx0 - 62.0 * s, cy0, cx0 - 6.0 * s, cy1);
        let act = crate::preview_ui_state::PreviewAction::ToggleHex;
        let active = info.ui.force_hex;
        p.fill_round(
            hex_rc,
            4.0 * s,
            if active {
                pal.accent
            } else if info.ui.hot.as_ref() == Some(&act) {
                pal.card_hover
            } else {
                pal.card
            },
        );
        p.text(
            if active { "Normal" } else { "Hex" },
            &fonts.caption,
            hex_rc,
            if active { pal.base } else { pal.text_muted },
        );
        info.ui.hits.push((hex_rc, act));
    }

    let media_top = (PAD_DIP + 22.0) * s;
    let media_bottom = (h * 0.66).max(200.0 * s);
    let area = (pad, media_top, w - pad, media_bottom);
    let mut video_rect = None;
    let mut y_after = media_bottom + 12.0 * s;

    match info.preview {
        Preview::Image {
            width,
            height,
            pixels,
        } => {
            draw_pixels(p, *width, *height, pixels, area);
        }
        Preview::Text(text) => {
            draw_text_card(p, text, area, false, info.ui);
        }
        Preview::PartialText { text, .. } => {
            draw_text_card(p, text, area, true, info.ui);
        }
        Preview::Markdown(doc) => {
            y_after = crate::preview_md_view::paint_markdown(p, info.ui, doc, area);
        }
        Preview::Font(fp) => {
            y_after = crate::preview_font_view::paint_font(p, info.ui, fp, area);
        }
        Preview::Hex(hp) => {
            y_after = crate::preview_hex_view::paint_hex(p, info.ui, hp, area);
        }
        Preview::Signed(sig) => {
            y_after = crate::preview_sign_view::paint_sign(p, info.ui, sig, area);
        }
        Preview::Zip(zp) => {
            y_after = crate::preview_zip_view::paint_zip(p, info.ui, zp, area);
        }
        Preview::Audio(meta) => {
            let (_, next_y) = crate::preview_media_view::paint_media(
                p,
                info.ui,
                info.player,
                Some(meta),
                false,
                area,
            );
            y_after = next_y;
        }
        Preview::Video { .. } => {
            let (vr, next_y) =
                crate::preview_media_view::paint_media(p, info.ui, info.player, None, true, area);
            video_rect = vr;
            y_after = next_y;
        }
        Preview::None | Preview::Folder { .. } => {
            let icon = 88.0 * s;
            let x = (w - icon) / 2.0;
            let y = media_top + ((media_bottom - media_top).max(icon) - icon) / 2.0;
            if info.is_network {
                let glyph = if e.is_dir { "\u{E8CE}" } else { "\u{E968}" };
                crate::paint::paint_glyph(p, px_rect(x, y, x + icon, y + icon), glyph, pal.accent);
            } else if let Some(bmp) = icons.and_then(|ic| ic.get_large(p.dc, e)) {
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
            } else {
                let glyph = if e.is_dir { "\u{E8B7}" } else { "\u{E8A5}" };
                crate::paint::paint_glyph(p, px_rect(x, y, x + icon, y + icon), glyph, pal.accent);
            }
        }
    }

    let mut y = y_after.min(h - 110.0 * s).max(media_top + 40.0 * s);
    if y + 40.0 * s <= h {
        p.text_raw(
            &e.name,
            &fonts.caption,
            px_rect(pad, y, w - pad, y + 36.0 * s),
            pal.text,
        );
        y += 40.0 * s;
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
            if y + 20.0 * s > h {
                break;
            }
            p.text(
                label,
                &fonts.header,
                px_rect(pad, y, pad + 86.0 * s, y + 20.0 * s),
                pal.text_muted,
            );
            p.text(
                &value,
                &fonts.body,
                px_rect(pad + 88.0 * s, y, w - pad, y + 20.0 * s),
                pal.text,
            );
            y += 22.0 * s;
        }
    }
    video_rect
}

fn draw_text_card(
    p: &mut Painter,
    text: &str,
    area: (f32, f32, f32, f32),
    partial: bool,
    ui: &mut crate::preview_ui_state::PreviewUiState,
) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let card = px_rect(
        area.0 - 4.0 * s,
        area.1 - 4.0 * s,
        area.2 + 4.0 * s,
        area.3 + 4.0 * s,
    );
    p.fill_round(card, 8.0 * s, pal.card);
    let mut top = area.1;
    if partial {
        let banner = px_rect(area.0, top, area.2, top + 22.0 * s);
        p.fill_round(banner, 4.0 * s, luna_render::rgba(105, 72, 16, 0.45));
        p.text(
            "Partial preview",
            &fonts.caption,
            banner,
            luna_render::rgba(245, 185, 70, 1.0),
        );
        top += 26.0 * s;
    }
    let mono_font = match crate::display::opts().preview_text_size {
        crate::display::TextSize::Small => &fonts.mono_sm,
        crate::display::TextSize::Medium => &fonts.mono,
        crate::display::TextSize::Large => &fonts.mono_lg,
    };
    let scroll_chars = (ui.scroll_y / (16.0 * s)).floor() as usize;
    let clipped: String = text
        .lines()
        .skip(scroll_chars)
        .take(80)
        .collect::<Vec<_>>()
        .join("\n");
    ui.max_scroll = (text.lines().count() as f32 * 16.0 * s - (area.3 - top)).max(0.0);
    p.text_raw(
        &clipped,
        mono_font,
        px_rect(area.0, top, area.2, area.3),
        pal.text,
    );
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
