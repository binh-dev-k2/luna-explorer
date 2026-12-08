//! Font preview view: custom DirectWrite in-memory collection (never installed into OS),
//! multi-size samples ("Aa", alphabet, digits, Vietnamese), `.ttc` face switcher, and metadata.

use luna_core::path::to_wide_z;
use luna_core::preview_font::FontPreview;
use luna_render::{px_rect, RectF};
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::core::{w, PCWSTR};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory5, IDWriteFontCollection,
    DWRITE_FACTORY_TYPE_ISOLATED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL,
};

use crate::preview_ui_state::{FontCollectionCache, PreviewAction, PreviewUiState};

/// Draws custom-loaded font samples, `.ttc` face switcher, and font metadata rows.
pub fn paint_font(
    p: &mut Painter,
    ui: &mut PreviewUiState,
    fp: &FontPreview,
    area: (f32, f32, f32, f32),
) -> f32 {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let (ax0, ay0, ax1, ay1) = area;
    let w = (ax1 - ax0).max(120.0 * s);
    let mut y = ay0;

    let face_idx = ui.font_face_idx.min(fp.faces.len().saturating_sub(1));
    let meta = &fp.faces[face_idx];

    // Header bar with font family + container pill (+ TTC face switcher if multi-face)
    let hdr_rc = px_rect(ax0, y, ax0 + w, y + 32.0 * s);
    p.fill_round(hdr_rc, 8.0 * s, pal.card);
    p.text_raw(
        &format!("{}  \u{2022}  {}", meta.family, fp.container),
        &fonts.header,
        px_rect(
            ax0 + 10.0 * s,
            y + 6.0 * s,
            ax0 + w - 90.0 * s,
            y + 28.0 * s,
        ),
        pal.text,
    );
    if fp.faces.len() > 1 {
        let prev_rc = px_rect(
            ax0 + w - 86.0 * s,
            y + 4.0 * s,
            ax0 + w - 62.0 * s,
            y + 28.0 * s,
        );
        let next_rc = px_rect(
            ax0 + w - 28.0 * s,
            y + 4.0 * s,
            ax0 + w - 4.0 * s,
            y + 28.0 * s,
        );
        let lbl_rc = px_rect(prev_rc.right, y + 6.0 * s, next_rc.left, y + 28.0 * s);
        p.fill_round(prev_rc, 4.0 * s, pal.base);
        p.fill_round(next_rc, 4.0 * s, pal.base);
        p.text("<", &fonts.caption, prev_rc, pal.text);
        p.text(">", &fonts.caption, next_rc, pal.text);
        p.text_raw(
            &format!("{}/{}", face_idx + 1, fp.faces.len()),
            &fonts.caption,
            lbl_rc,
            pal.text_muted,
        );
        ui.hits.push((prev_rc, PreviewAction::FontPrevFace));
        ui.hits.push((next_rc, PreviewAction::FontNextFace));
    }
    y += 40.0 * s;

    // Sample specimens rendered with DirectWrite custom in-memory collection (no OS install)
    ensure_font_collection(ui, fp);
    let sample_h = (ay1 - y).clamp(150.0 * s, 260.0 * s);
    let sample_rc = px_rect(ax0, y, ax0 + w, y + sample_h);
    p.fill_round(sample_rc, 8.0 * s, pal.card);
    if let Some(ref cache) = ui.font_cache {
        draw_samples(p, cache, meta.family.as_str(), sample_rc, s);
    }
    y += sample_h + 12.0 * s;

    // Metadata key/value list
    let scripts = meta.scripts.join(", ");
    let mut rows: Vec<(&'static str, String)> = vec![
        ("Family", meta.family.clone()),
        ("Style", meta.style.clone()),
        ("Glyphs", meta.glyph_count.to_string()),
        ("Scripts", scripts),
    ];
    if !meta.version.is_empty() {
        rows.push(("Version", meta.version.clone()));
    }
    if !meta.manufacturer.is_empty() {
        rows.push(("Foundry", meta.manufacturer.clone()));
    }
    for (k, v) in rows {
        p.text(
            k,
            &fonts.header,
            px_rect(ax0, y, ax0 + 82.0 * s, y + 20.0 * s),
            pal.text_muted,
        );
        p.text_raw(
            &v,
            &fonts.body,
            px_rect(ax0 + 84.0 * s, y, ax0 + w, y + 20.0 * s),
            pal.text,
        );
        y += 22.0 * s;
    }
    ui.max_scroll = 0.0;
    y + 6.0 * s
}

fn ensure_font_collection(ui: &mut PreviewUiState, fp: &FontPreview) {
    if ui.font_cache.as_ref().is_some_and(|c| c.path == fp.path) {
        return;
    }
    if let Some(cache) = build_font_collection(&fp.path, &fp.sfnt_bytes) {
        ui.font_cache = Some(cache);
    }
}

fn build_font_collection(path: &str, sfnt_bytes: &[u8]) -> Option<FontCollectionCache> {
    let size = u32::try_from(sfnt_bytes.len()).ok()?;
    // SAFETY: Keeps isolated factory + registered in-memory loader alive cleanly until cache drops.
    unsafe {
        let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED).ok()?;
        let base_factory: IDWriteFactory = windows::core::Interface::cast(&factory).ok()?;
        let loader = factory.CreateInMemoryFontFileLoader().ok()?;
        base_factory.RegisterFontFileLoader(&loader).ok()?;
        let built = (|| {
            let file = loader
                .CreateInMemoryFontFileReference(
                    &base_factory,
                    sfnt_bytes.as_ptr().cast(),
                    size,
                    None,
                )
                .ok()?;
            let builder = factory.CreateFontSetBuilder().ok()?;
            builder.AddFontFile(&file).ok()?;
            let set = builder.CreateFontSet().ok()?;
            factory.CreateFontCollectionFromFontSet(&set).ok()
        })();
        match built {
            Some(col) => Some(FontCollectionCache {
                path: path.to_owned(),
                factory: base_factory,
                loader,
                collection: Some(col),
            }),
            None => {
                let _ = base_factory.UnregisterFontFileLoader(&loader);
                None
            }
        }
    }
}

fn draw_samples(p: &mut Painter, cache: &FontCollectionCache, family: &str, box_rc: RectF, s: f32) {
    let pal = palette();
    let samples: [(f32, &str); 5] = [
        (30.0 * s, "Aa Bb Cc 0123"),
        (17.0 * s, "ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        (16.0 * s, "abcdefghijklmnopqrstuvwxyz"),
        (15.0 * s, "0123456789  !@#$%^&*()_+-="),
        (15.0 * s, "Ti\u{1EBF}ng Vi\u{1EC7}t c\u{00F3} d\u{1EA5}u: \u{0102} \u{00C2} \u{0110} \u{00CA} \u{00D4} \u{01A0} \u{01AF} \u{1EC7}"),
    ];
    let wide_family = to_wide_z(family);
    let Some(ref col) = cache.collection else {
        return;
    };
    let Ok(base_col): windows::core::Result<IDWriteFontCollection> =
        windows::core::Interface::cast(col)
    else {
        return;
    };
    // SAFETY: Uses the exact isolated factory owning `cache.collection` to create text formats.
    unsafe {
        let dw = &cache.factory;
        p.dc.PushAxisAlignedClip(
            &raw const box_rc,
            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED,
        );
        p.brush.SetColor(&raw const pal.text);
        let mut cy = box_rc.top + 10.0 * s;
        for (px, line) in samples {
            if cy >= box_rc.bottom - 8.0 * s {
                break;
            }
            if let Ok(fmt) = dw.CreateTextFormat(
                PCWSTR(wide_family.as_ptr()),
                Some(&base_col),
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                px,
                w!("en-US"),
            ) {
                let wide: Vec<u16> = line.encode_utf16().collect();
                let rc = D2D_RECT_F {
                    left: box_rc.left + 12.0 * s,
                    top: cy,
                    right: box_rc.right - 12.0 * s,
                    bottom: (cy + px * 1.35).min(box_rc.bottom - 4.0 * s),
                };
                p.dc.DrawText(
                    &wide,
                    &fmt,
                    &raw const rc,
                    &p.brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            cy += px * 1.45 + 4.0 * s;
        }
        p.dc.PopAxisAlignedClip();
    }
}
