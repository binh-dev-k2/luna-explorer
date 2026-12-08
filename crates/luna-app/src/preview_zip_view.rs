//! ZIP / JAR / APK / DOCX tree & in-memory entry preview painter.

use luna_core::format;
use luna_core::preview_zip::{ZipInner, ZipPreview};
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

use crate::preview_pane::draw_pixels;
use crate::preview_ui_state::{PreviewAction, PreviewUiState};

pub fn paint_zip(
    p: &mut Painter,
    ui: &mut PreviewUiState,
    zp: &ZipPreview,
    area: (f32, f32, f32, f32),
) -> f32 {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let (ax0, ay0, ax1, ay1) = area;
    let w = (ax1 - ax0).max(120.0 * s);
    let mut y = ay0;

    // Archive summary header
    let sum_rc = px_rect(ax0, y, ax0 + w, y + 40.0 * s);
    p.fill_round(sum_rc, 8.0 * s, pal.card);
    let line1 = format!(
        "{} {} \u{2022} {}",
        zp.total_items,
        crate::i18n::ts("items"),
        format::bytes(zp.total_uncompressed),
    );
    let line2 = format!(
        "{}: {:.1}% ({})",
        crate::i18n::ts("Ratio"),
        zp.ratio_pct,
        format::bytes(zp.total_compressed),
    );
    p.text_raw(
        &line1,
        &fonts.header,
        px_rect(ax0 + 10.0 * s, y + 4.0 * s, ax0 + w - 8.0 * s, y + 22.0 * s),
        pal.text,
    );
    p.text_raw(
        &line2,
        &fonts.caption_left,
        px_rect(
            ax0 + 10.0 * s,
            y + 21.0 * s,
            ax0 + w - 8.0 * s,
            y + 38.0 * s,
        ),
        pal.text_muted,
    );
    y += 48.0 * s;

    let avail_h = (ay1 - y).max(160.0 * s);
    let tree_h = if ui.zip_inner.is_some() {
        (avail_h * 0.50).max(110.0 * s)
    } else {
        avail_h
    };
    let tree_rc = px_rect(ax0, y, ax0 + w, y + tree_h);
    p.fill_round(tree_rc, 8.0 * s, pal.card);

    let row_h = 22.0 * s;
    let total_rows_h = zp.items.len() as f32 * row_h + 12.0 * s;
    ui.max_scroll = (total_rows_h - tree_h).max(0.0);
    let scroll = ui.scroll_y.clamp(0.0, ui.max_scroll);

    // SAFETY: Clips ZIP tree rows inside the card bounds cleanly.
    unsafe {
        p.dc.PushAxisAlignedClip(
            &raw const tree_rc,
            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED,
        )
    };
    let first = (scroll / row_h).floor() as usize;
    let vis = ((tree_h / row_h).ceil() as usize + 2).min(zp.items.len().saturating_sub(first));
    for idx in first..first + vis {
        let rec = &zp.items[idx];
        let ry = y + 6.0 * s + idx as f32 * row_h - scroll;
        let row_rc = px_rect(ax0 + 4.0 * s, ry, ax0 + w - 4.0 * s, ry + row_h);
        let depth = rec.path.bytes().filter(|&b| b == b'/').count().min(6) as f32;
        let indent = 8.0 * s + depth * 12.0 * s;
        let leaf = rec.path.rsplit('/').next().unwrap_or(&rec.path);
        let selected = ui.zip_selected.as_deref() == Some(rec.path.as_str());
        if selected {
            p.fill_round(row_rc, 4.0 * s, pal.selected);
        }
        let prefix = if rec.is_dir { "\u{1F4C1} " } else { "" };
        p.text_raw(
            &format!("{prefix}{leaf}"),
            &fonts.body,
            px_rect(ax0 + indent, ry + 1.0 * s, ax0 + w - 68.0 * s, ry + row_h),
            if rec.is_dir { pal.text_muted } else { pal.text },
        );
        if !rec.is_dir {
            p.text_raw(
                &format::bytes(rec.size),
                &fonts.body_right,
                px_rect(
                    ax0 + w - 66.0 * s,
                    ry + 1.0 * s,
                    ax0 + w - 8.0 * s,
                    ry + row_h,
                ),
                pal.text_muted,
            );
            ui.hits
                .push((row_rc, PreviewAction::ZipSelectEntry(rec.path.clone())));
        }
    }
    // SAFETY: Balances PushAxisAlignedClip above.
    unsafe { p.dc.PopAxisAlignedClip() };
    y += tree_h + 8.0 * s;

    if let Some(inner) = &ui.zip_inner {
        let sub_bottom = ay1.max(y + 120.0 * s);
        let sub_rc = px_rect(ax0, y, ax0 + w, sub_bottom);
        p.fill_round(sub_rc, 8.0 * s, pal.card);
        match inner {
            ZipInner::Text(t) => p.text_raw(
                t,
                &fonts.mono_sm,
                px_rect(
                    ax0 + 8.0 * s,
                    y + 6.0 * s,
                    ax0 + w - 8.0 * s,
                    sub_bottom - 6.0 * s,
                ),
                pal.text,
            ),
            ZipInner::Image {
                width,
                height,
                pixels,
            } => draw_pixels(
                p,
                *width,
                *height,
                pixels,
                (
                    ax0 + 8.0 * s,
                    y + 6.0 * s,
                    ax0 + w - 8.0 * s,
                    sub_bottom - 6.0 * s,
                ),
            ),
            ZipInner::Error(msg) => p.text_raw(
                msg,
                &fonts.caption_left,
                px_rect(
                    ax0 + 8.0 * s,
                    y + 8.0 * s,
                    ax0 + w - 8.0 * s,
                    sub_bottom - 6.0 * s,
                ),
                pal.text_muted,
            ),
        }
        return sub_bottom + 6.0 * s;
    }
    y
}
