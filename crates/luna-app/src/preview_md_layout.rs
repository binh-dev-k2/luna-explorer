//! DirectWrite text-layout, span styling (bold/italic/strike/mono/links), and table painter.

use luna_core::preview_md::MdRun;
use luna_render::{px_rect, RectF};
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP;
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
};

use crate::preview_ui_state::{PreviewAction, PreviewUiState};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_runs(
    p: &mut Painter,
    dw: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    runs: &[MdRun],
    x: f32,
    y: f32,
    max_w: f32,
    ui: &mut PreviewUiState,
    clip: &RectF,
    is_heading: bool,
) -> f32 {
    let mut joined = String::new();
    let mut spans: Vec<(u32, u32, &MdRun)> = Vec::with_capacity(runs.len());
    for r in runs {
        let start = joined.encode_utf16().count() as u32;
        joined.push_str(&r.text);
        let len = joined.encode_utf16().count() as u32 - start;
        spans.push((start, len, r));
    }
    let wide: Vec<u16> = joined.encode_utf16().collect();
    // SAFETY: Builds IDWriteTextLayout over live `wide` buffer and queries metrics/draws cleanly.
    unsafe {
        let Ok(layout) = dw.CreateTextLayout(&wide, fmt, max_w.max(20.0), 4000.0) else {
            return 20.0;
        };
        let pal = palette();
        let link_brush = p.dc.CreateSolidColorBrush(&raw const pal.accent, None).ok();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        let _ = layout.GetMetrics(&raw mut metrics);
        let h = metrics.height.max(18.0);
        if y + h < clip.top || y > clip.bottom {
            return h;
        }
        let mono_w = windows::core::w!("Cascadia Mono");
        for (start, len, r) in spans {
            let range = DWRITE_TEXT_RANGE {
                startPosition: start,
                length: len,
            };
            if r.bold || is_heading {
                let w = if is_heading {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_BOLD
                };
                let _ = layout.SetFontWeight(w, range);
            }
            if r.italic {
                let _ = layout.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range);
            }
            if r.strike {
                let _ = layout.SetStrikethrough(true, range);
            }
            if r.code {
                let _ = layout.SetFontFamilyName(mono_w, range);
            }
            if let Some(ref url) = r.link {
                let _ = layout.SetUnderline(true, range);
                if let Some(ref br) = link_brush {
                    let _ = layout.SetDrawingEffect(br, range);
                }
                let hit = px_rect(x, y, x + max_w, (y + h).min(clip.bottom));
                if y >= clip.top {
                    ui.hits.push((hit, PreviewAction::MdOpenLink(url.clone())));
                }
            }
        }
        draw_layout_at(p, &layout, x, y, pal.text);
        h
    }
}

pub(super) fn measure_runs_height(
    dw: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    runs: &[MdRun],
    max_w: f32,
) -> f32 {
    let joined: String = runs.iter().map(|r| r.text.as_str()).collect();
    let wide: Vec<u16> = joined.encode_utf16().collect();
    // SAFETY: Queries height metric on temporary layout.
    unsafe {
        dw.CreateTextLayout(&wide, fmt, max_w.max(20.0), 4000.0)
            .ok()
            .and_then(|l| {
                let mut m = DWRITE_TEXT_METRICS::default();
                l.GetMetrics(&raw mut m).ok().map(|()| m.height.max(18.0))
            })
            .unwrap_or(20.0)
    }
}

pub(super) fn measure_mono_block(
    dw: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    text: &str,
    max_w: f32,
) -> (f32, Option<IDWriteTextLayout>) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: Measures fenced code block height via DirectWrite.
    unsafe {
        let Ok(l) = dw.CreateTextLayout(&wide, fmt, max_w.max(20.0), 4000.0) else {
            return (20.0, None);
        };
        let mut m = DWRITE_TEXT_METRICS::default();
        let _ = l.GetMetrics(&raw mut m);
        (m.height.max(18.0), Some(l))
    }
}

pub(super) fn draw_layout_at(
    p: &mut Painter,
    layout: &IDWriteTextLayout,
    x: f32,
    y: f32,
    color: luna_render::Color,
) {
    // SAFETY: Draws text layout at `(x, y)` on live D2D context.
    unsafe {
        p.brush.SetColor(&raw const color);
        p.dc.DrawTextLayout(
            windows_numerics::Vector2 { X: x, Y: y },
            layout,
            &p.brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_table(
    p: &mut Painter,
    dw: &IDWriteFactory,
    header: &[Vec<MdRun>],
    rows: &[Vec<Vec<MdRun>>],
    x: f32,
    y: f32,
    w: f32,
    s: f32,
    ui: &mut PreviewUiState,
    clip: &RectF,
) -> f32 {
    let cols = header.len().max(rows.first().map_or(1, Vec::len)).max(1);
    let cw = (w / cols as f32).max(36.0 * s);
    let pal = palette();
    let mut cy = y;
    let mut draw_row = |cy_ref: &mut f32, cells: &[Vec<MdRun>], bold: bool| {
        let row_h = cells
            .iter()
            .map(|c| measure_runs_height(dw, &p.fonts.body, c, cw - 8.0 * s) + 6.0 * s)
            .fold(22.0 * s, f32::max);
        let row_rc = px_rect(x, *cy_ref, x + w, *cy_ref + row_h);
        if row_rc.bottom >= clip.top && row_rc.top <= clip.bottom {
            p.stroke_round(row_rc, 2.0 * s, pal.divider, 1.0);
            for (ci, cell) in cells.iter().take(cols).enumerate() {
                draw_runs(
                    p,
                    dw,
                    &p.fonts.body,
                    cell,
                    x + ci as f32 * cw + 4.0 * s,
                    *cy_ref + 3.0 * s,
                    cw - 8.0 * s,
                    ui,
                    clip,
                    bold,
                );
            }
        }
        *cy_ref += row_h;
    };
    if !header.is_empty() {
        draw_row(&mut cy, header, true);
    }
    for r in rows {
        draw_row(&mut cy, r, false);
    }
    cy - y + 8.0 * s
}
