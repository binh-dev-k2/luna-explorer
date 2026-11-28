//! Painting for the toolbar, column header, rows and empty-state notice.

use std::ops::Range;

use crate::icons::IconCache;
use crate::layout::{button_x, columns, BUTTONS};
use crate::selection::Selection;
use luna_core::format;
use luna_core::sort::SortKey;
use luna_core::FileEntry;
use luna_render::{px_rect, rgba, Color};
use luna_ui::theme::PALETTE;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;

/// One breadcrumb segment already positioned by the scene.
pub struct Crumb {
    pub label: String,
    pub x0: f32,
    pub x1: f32,
}

pub struct ToolbarState<'a> {
    pub enabled: [bool; 4],
    pub crumbs: &'a [Crumb],
    pub truncated: bool,
    pub status: &'a str,
}

pub fn toolbar(p: &mut Painter, width: f32, height: f32, st: &ToolbarState) {
    let s = p.scale;
    p.fill(px_rect(0.0, 0.0, width, height), rgba(18, 20, 34, 0.55));
    p.fill(px_rect(0.0, height - 1.0, width, height), PALETTE.divider);
    let fonts = p.fonts;
    let (top, bottom) = (7.0 * s, height - 7.0 * s);
    for (i, button) in BUTTONS.iter().enumerate() {
        let (a, b) = button_x(i, s);
        let color = if st.enabled[i] {
            PALETTE.text
        } else {
            rgba(120, 124, 150, 0.45)
        };
        p.text(
            button.glyph(),
            &fonts.icons,
            px_rect(a, top, b, bottom),
            color,
        );
    }
    let bar_left = st.crumbs.first().map_or(0.0, |c| c.x0) - 10.0 * s;
    let bar_right = width - 150.0 * s;
    if bar_right > bar_left {
        p.fill_round(
            px_rect(bar_left, top, bar_right, bottom),
            6.0 * s,
            rgba(255, 255, 255, 0.05),
        );
    }
    if st.truncated {
        if let Some(c) = st.crumbs.first() {
            p.text(
                "\u{2026}",
                &fonts.title,
                px_rect(c.x0 - 22.0 * s, top, c.x0, bottom),
                PALETTE.text_muted,
            );
        }
    }
    let last = st.crumbs.len().saturating_sub(1);
    for (i, c) in st.crumbs.iter().enumerate() {
        let color = if i == last {
            PALETTE.text
        } else {
            PALETTE.text_muted
        };
        p.text(
            &c.label,
            &fonts.title,
            px_rect(c.x0, top, c.x1 + 2.0, bottom),
            color,
        );
        if i < last {
            p.text(
                "\u{203A}",
                &fonts.title,
                px_rect(c.x1 + 4.0 * s, top, c.x1 + 18.0 * s, bottom),
                PALETTE.text_muted,
            );
        }
    }
    p.text(
        st.status,
        &fonts.body_right,
        px_rect(width - 145.0 * s, top, width - 14.0 * s, bottom),
        PALETTE.text_muted,
    );
}

pub fn header(p: &mut Painter, width: f32, height: f32, sort: SortKey, descending: bool) {
    let s = p.scale;
    let c = columns(width, s);
    p.fill(px_rect(0.0, 0.0, width, height), PALETTE.header_bg);
    p.fill(px_rect(0.0, height - 1.0, width, height), PALETTE.divider);
    let fonts = p.fonts;
    let arrow = if descending { " \u{2193}" } else { " \u{2191}" };
    let cols = [
        ("Name", c.name, SortKey::Name),
        ("Date modified", c.date, SortKey::Modified),
        ("Type", c.kind, SortKey::Type),
        ("Size", c.size, SortKey::Size),
    ];
    for (title, (x0, x1), key) in cols {
        let label = if key == sort {
            format!("{title}{arrow}")
        } else {
            title.to_owned()
        };
        let color = if key == sort {
            PALETTE.text
        } else {
            PALETTE.text_muted
        };
        p.text(&label, &fonts.header, px_rect(x0, 0.0, x1, height), color);
    }
}

pub struct RowStyle<'a> {
    pub row_h: f32,
    pub width: f32,
    pub selection: &'a Selection,
    pub hover: Option<usize>,
}

pub fn rows(
    p: &mut Painter,
    icons: &IconCache,
    entries: &[FileEntry],
    range: Range<usize>,
    st: &RowStyle,
) {
    let s = p.scale;
    let c = columns(st.width, s);
    let fonts = p.fonts;
    for i in range {
        let Some(e) = entries.get(i) else { break };
        let top = i as f32 * st.row_h;
        let bottom = top + st.row_h;
        let band = px_rect(4.0 * s, top + 1.0, st.width - 4.0 * s, bottom - 1.0);
        if st.selection.contains(i) {
            p.fill_round(band, 5.0 * s, PALETTE.selected);
            if st.selection.focus == Some(i) {
                p.fill_round(
                    px_rect(4.0 * s, top + 6.0 * s, 7.0 * s, bottom - 6.0 * s),
                    1.5 * s,
                    PALETTE.selected_edge,
                );
            }
        } else if st.hover == Some(i) {
            p.fill_round(band, 5.0 * s, PALETTE.hover);
        } else if i % 2 == 1 {
            p.fill(px_rect(0.0, top, st.width, bottom), PALETTE.row_alt);
        }
        let icon = 16.0 * s;
        let iy = top + (st.row_h - icon) / 2.0;
        let dest = px_rect(c.icon_x, iy, c.icon_x + icon, iy + icon);
        match icons.get(p.dc, e) {
            // SAFETY: Bitmap was created on this context's device; `dest` is a local.
            Some(bmp) => unsafe {
                p.dc.DrawBitmap(
                    &bmp,
                    Some(&raw const dest),
                    1.0,
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    None,
                    None,
                );
            },
            None => {
                let radius = if e.is_dir { 3.0 * s } else { 2.0 * s };
                p.fill_round(dest, radius, icon_color(e));
            }
        }
        let name_color = if e.is_hidden() {
            PALETTE.text_muted
        } else {
            PALETTE.text
        };
        p.text(
            &e.name,
            &fonts.body,
            px_rect(c.name.0, top, c.name.1, bottom),
            name_color,
        );
        p.text(
            &format::filetime(e.modified),
            &fonts.body,
            px_rect(c.date.0, top, c.date.1, bottom),
            PALETTE.text_muted,
        );
        p.text(
            &format::type_label(e),
            &fonts.body,
            px_rect(c.kind.0, top, c.kind.1, bottom),
            PALETTE.text_muted,
        );
        p.text(
            &format::size(e),
            &fonts.body_right,
            px_rect(c.size.0, top, c.size.1, bottom),
            PALETTE.text_muted,
        );
    }
}

/// Placeholder icon color by kind until shell icons arrive (M1b).
fn icon_color(e: &FileEntry) -> Color {
    if e.is_dir {
        return rgba(236, 192, 88, 0.95);
    }
    match e.ext().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" => rgba(94, 186, 125, 0.95),
        "mp4" | "mkv" | "mov" | "avi" | "webm" => rgba(110, 160, 240, 0.95),
        "mp3" | "wav" | "flac" | "m4a" => rgba(230, 120, 190, 0.95),
        "pdf" => rgba(225, 92, 92, 0.95),
        "zip" | "rar" | "7z" | "tar" | "gz" => rgba(176, 132, 220, 0.95),
        "exe" | "msi" | "bat" | "cmd" | "ps1" => rgba(120, 210, 220, 0.95),
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" => rgba(90, 140, 230, 0.95),
        _ => rgba(150, 160, 190, 0.85),
    }
}

pub fn notice(p: &mut Painter, x: f32, w: f32, h: f32, text: &str) {
    let fonts = p.fonts;
    p.text(
        text,
        &fonts.title,
        px_rect(x, 0.0, w, h),
        PALETTE.text_muted,
    );
}
