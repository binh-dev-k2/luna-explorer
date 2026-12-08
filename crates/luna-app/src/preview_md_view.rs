//! Rich Markdown renderer via DirectWrite `IDWriteTextLayout` (headings, bold/italic/strike,
//! inline/block code, nested & task lists, quotes, rules, GFM tables, clickable links, local images).

#[path = "preview_md_layout.rs"]
mod layout;

use layout::{draw_layout_at, draw_runs, draw_table, measure_mono_block, measure_runs_height};
use luna_core::preview_md::{ListMarker, MarkdownDoc, MdBlock};
use luna_render::{px_rect, rgba, RectF};
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap1, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, D2D1_INTERPOLATION_MODE_LINEAR,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use crate::preview_ui_state::{PreviewAction, PreviewUiState};

/// Draws styled Markdown blocks inside a scrollable viewport and collects clickable link bounds.
pub fn paint_markdown(
    p: &mut Painter,
    ui: &mut PreviewUiState,
    doc: &MarkdownDoc,
    area: (f32, f32, f32, f32),
) -> f32 {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let (ax0, ay0, ax1, ay1) = area;
    let w = (ax1 - ax0).max(120.0 * s);
    let view_rc = px_rect(ax0, ay0, ax0 + w, ay1.max(ay0 + 140.0 * s));
    p.fill_round(view_rc, 8.0 * s, pal.card);

    let pad = 12.0 * s;
    let inner_w = (w - 2.0 * pad).max(60.0 * s);
    let mut y = ay0 + pad - ui.scroll_y.clamp(0.0, ui.max_scroll.max(0.0));
    let mut total_h = pad * 2.0;

    // SAFETY: Shared DirectWrite factory + clip rect matching view card bounds.
    let Ok(dw) = (unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) })
    else {
        return ay1;
    };
    // SAFETY: Pushes clip popped symmetrically at function end.
    unsafe {
        p.dc.PushAxisAlignedClip(
            &raw const view_rc,
            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED,
        );
    }

    if doc.partial {
        let banner = px_rect(ax0 + pad, y, ax0 + w - pad, y + 24.0 * s);
        p.fill_round(banner, 5.0 * s, rgba(105, 72, 16, 0.45));
        p.text(
            "Partial preview",
            &fonts.caption,
            banner,
            rgba(245, 185, 70, 1.0),
        );
        y += 30.0 * s;
        total_h += 30.0 * s;
    }

    for block in &doc.blocks {
        let adv = match block {
            MdBlock::Heading { level, runs } => {
                let fmt = if *level <= 2 {
                    &fonts.title
                } else {
                    &fonts.header
                };
                let h = draw_runs(p, &dw, fmt, runs, ax0 + pad, y, inner_w, ui, &view_rc, true);
                h + 8.0 * s
            }
            MdBlock::Paragraph(runs) => {
                let h = draw_runs(
                    p,
                    &dw,
                    &fonts.body,
                    runs,
                    ax0 + pad,
                    y,
                    inner_w,
                    ui,
                    &view_rc,
                    false,
                );
                h + 8.0 * s
            }
            MdBlock::CodeBlock { lang, code } => {
                let top_pad = if lang.is_empty() { 8.0 * s } else { 22.0 * s };
                let (h, layout) = measure_mono_block(&dw, &fonts.mono_sm, code, inner_w - 16.0 * s);
                let box_h = h + top_pad + 8.0 * s;
                let card = px_rect(ax0 + pad, y, ax0 + w - pad, y + box_h);
                if card.bottom >= view_rc.top && card.top <= view_rc.bottom {
                    p.fill_round(card, 6.0 * s, pal.base);
                    if !lang.is_empty() {
                        p.text_raw(
                            lang,
                            &fonts.caption_left,
                            px_rect(
                                card.left + 8.0 * s,
                                card.top + 3.0 * s,
                                card.right - 8.0 * s,
                                card.top + 20.0 * s,
                            ),
                            pal.accent,
                        );
                    }
                    if let Some(l) = layout {
                        draw_layout_at(p, &l, card.left + 8.0 * s, card.top + top_pad, pal.text);
                    }
                }
                box_h + 8.0 * s
            }
            MdBlock::ListItem {
                depth,
                marker,
                runs,
            } => {
                let indent = pad + f32::from(*depth) * 14.0 * s;
                let prefix = match marker {
                    ListMarker::Bullet => "\u{2022}".to_owned(),
                    ListMarker::Ordered(n) => format!("{n}."),
                    ListMarker::Task(true) => "\u{2611}".to_owned(),
                    ListMarker::Task(false) => "\u{2610}".to_owned(),
                };
                p.text_raw(
                    &prefix,
                    &fonts.body,
                    px_rect(ax0 + indent, y, ax0 + indent + 20.0 * s, y + 22.0 * s),
                    pal.accent,
                );
                let h = draw_runs(
                    p,
                    &dw,
                    &fonts.body,
                    runs,
                    ax0 + indent + 18.0 * s,
                    y,
                    (inner_w - indent - 18.0 * s + pad).max(40.0 * s),
                    ui,
                    &view_rc,
                    false,
                );
                h + 4.0 * s
            }
            MdBlock::BlockQuote(runs) => {
                let h = measure_runs_height(&dw, &fonts.body, runs, inner_w - 14.0 * s);
                let bar = px_rect(ax0 + pad, y + 2.0 * s, ax0 + pad + 3.0 * s, y + h);
                if bar.bottom >= view_rc.top && bar.top <= view_rc.bottom {
                    p.fill_round(bar, 1.5 * s, pal.accent);
                }
                let _ = draw_runs(
                    p,
                    &dw,
                    &fonts.body,
                    runs,
                    ax0 + pad + 12.0 * s,
                    y,
                    inner_w - 12.0 * s,
                    ui,
                    &view_rc,
                    false,
                );
                h + 8.0 * s
            }
            MdBlock::Rule => {
                let line = px_rect(ax0 + pad, y + 4.0 * s, ax0 + w - pad, y + 5.5 * s);
                if line.bottom >= view_rc.top && line.top <= view_rc.bottom {
                    p.fill(line, pal.divider);
                }
                10.0 * s
            }
            MdBlock::Table { header, rows } => {
                draw_table(p, &dw, header, rows, ax0 + pad, y, inner_w, s, ui, &view_rc)
            }
            MdBlock::Image {
                alt,
                local_path,
                remote_blocked,
            } => {
                if let Some(lp) = local_path {
                    draw_local_image(
                        p,
                        ui,
                        &lp.to_string_lossy(),
                        ax0 + pad,
                        y,
                        inner_w,
                        &view_rc,
                    )
                } else {
                    let msg = if *remote_blocked {
                        format!("[{} \u{2014} remote image blocked]", alt)
                    } else {
                        format!("[{alt}]")
                    };
                    p.text_raw(
                        &msg,
                        &fonts.caption_left,
                        px_rect(ax0 + pad, y, ax0 + w - pad, y + 20.0 * s),
                        pal.text_muted,
                    );
                    22.0 * s
                }
            }
        };
        y += adv;
        total_h += adv;
    }

    // Hover URL tooltip at bottom of hovered link
    if let Some(PreviewAction::MdOpenLink(url)) = &ui.hot {
        let bar = px_rect(
            view_rc.left + 8.0 * s,
            view_rc.bottom - 24.0 * s,
            view_rc.right - 8.0 * s,
            view_rc.bottom - 4.0 * s,
        );
        p.fill_round(bar, 4.0 * s, pal.base);
        p.text_raw(
            url,
            &fonts.caption_left,
            px_rect(
                bar.left + 6.0 * s,
                bar.top + 2.0 * s,
                bar.right - 6.0 * s,
                bar.bottom,
            ),
            pal.accent,
        );
    }

    // SAFETY: Balances PushAxisAlignedClip above.
    unsafe { p.dc.PopAxisAlignedClip() };
    ui.max_scroll = (total_h - (view_rc.bottom - view_rc.top)).max(0.0);
    view_rc.bottom + 8.0 * s
}

fn draw_local_image(
    p: &mut Painter,
    ui: &mut PreviewUiState,
    path: &str,
    x: f32,
    y: f32,
    max_w: f32,
    clip: &RectF,
) -> f32 {
    if !ui.md_images.contains_key(path) {
        let bmp = decode_bmp(p, path, 640);
        ui.md_images.insert(path.to_owned(), bmp);
    }
    let Some(Some(bmp)) = ui.md_images.get(path) else {
        return 0.0;
    };
    // SAFETY: Queries size & draws cached local D2D bitmap.
    unsafe {
        let sz = bmp.GetSize();
        let scale = (max_w / sz.width.max(1.0))
            .min(180.0 * p.scale / sz.height.max(1.0))
            .min(1.0);
        let (dw, dh) = (sz.width * scale, sz.height * scale);
        let dest = px_rect(x, y, x + dw, y + dh);
        if dest.bottom >= clip.top && dest.top <= clip.bottom {
            p.dc.DrawBitmap(
                bmp,
                Some(&raw const dest),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        }
        dh + 8.0 * p.scale
    }
}

fn decode_bmp(p: &Painter, path: &str, max_px: u32) -> Option<ID2D1Bitmap1> {
    let luna_core::preview::Preview::Image {
        width,
        height,
        pixels,
    } = luna_core::preview::load(
        path,
        std::path::Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or(""),
        max_px,
    )
    else {
        return None;
    };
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
    // SAFETY: Draws rounded-corner bitmap at `dest` cleanly.
    unsafe {
        p.dc.CreateBitmap(
            D2D_SIZE_U { width, height },
            Some(pixels.as_ptr().cast()),
            width * 4,
            &raw const props,
        )
        .ok()
    }
}
