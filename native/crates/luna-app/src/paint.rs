//! Painting for the toolbar, column header, rows and empty-state notice.

use std::ops::Range;

use crate::icons::IconCache;
use crate::layout::{button_x, columns, theme_button_x, Button, BUTTONS};
use crate::selection::Selection;
use luna_core::format;
use luna_core::sort::SortKey;
use luna_core::FileEntry;
use luna_render::{px_rect, rgba, Color};
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;

/// One breadcrumb segment already positioned by the scene.
pub struct Crumb {
    pub label: String,
    pub x0: f32,
    pub x1: f32,
}

/// Pointer state of the toolbar: hovered button/crumb and whether the mouse is down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hot {
    pub button: Option<Button>,
    pub crumb: Option<usize>,
    pub pressed: bool,
}

fn hot_fill(p: &Painter, r: luna_render::RectF, pressed: bool) {
    let color = if pressed {
        palette().selected
    } else {
        palette().hover
    };
    p.fill_round(r, 6.0 * p.scale, color);
}

pub struct ToolbarState<'a> {
    pub hot: Hot,
    pub enabled: [bool; 4],
    pub crumbs: &'a [Crumb],
    pub truncated: bool,
    pub search: SearchBox<'a>,
}

/// Search box content and focus state.
#[derive(Clone, Copy, Debug)]
pub struct SearchBox<'a> {
    pub query: &'a str,
    pub active: bool,
    /// Caret x offset from the start of the query text (pixels).
    pub caret: f32,
}

pub fn toolbar(p: &mut Painter, width: f32, height: f32, st: &ToolbarState) {
    let s = p.scale;
    p.fill(px_rect(0.0, 0.0, width, height), palette().surface);
    p.fill(px_rect(0.0, height - 1.0, width, height), palette().divider);
    let fonts = p.fonts;
    let (top, bottom) = (7.0 * s, height - 7.0 * s);
    for (i, button) in BUTTONS.iter().enumerate() {
        let (a, b) = button_x(i, s);
        if st.hot.button == Some(*button) && st.enabled[i] {
            hot_fill(p, px_rect(a, top, b, bottom), st.hot.pressed);
        }
        let color = if st.enabled[i] {
            palette().text
        } else {
            palette().text_disabled
        };
        p.text(
            button.glyph(),
            &fonts.icons,
            px_rect(a, top, b, bottom),
            color,
        );
    }
    let (ta, tb) = theme_button_x(width, s);
    if st.hot.button == Some(Button::Theme) {
        hot_fill(p, px_rect(ta, top, tb, bottom), st.hot.pressed);
    }
    p.text(
        Button::Theme.glyph(),
        &fonts.icons,
        px_rect(ta, top, tb, bottom),
        palette().text,
    );
    let (ha, hb) = crate::layout::help_button_x(width, s);
    if st.hot.button == Some(Button::Help) {
        hot_fill(p, px_rect(ha, top, hb, bottom), st.hot.pressed);
    }
    p.text(
        Button::Help.glyph(),
        &fonts.icons,
        px_rect(ha, top, hb, bottom),
        palette().text,
    );
    let bar_left = st.crumbs.first().map_or(0.0, |c| c.x0) - 10.0 * s;
    let bar_right = crate::layout::search_box_x(width, s).0 - 10.0 * s;
    if bar_right > bar_left {
        p.fill_round(
            px_rect(bar_left, top, bar_right, bottom),
            6.0 * s,
            palette().card,
        );
    }
    if st.truncated {
        if let Some(c) = st.crumbs.first() {
            p.text(
                "\u{2026}",
                &fonts.title,
                px_rect(c.x0 - 22.0 * s, top, c.x0, bottom),
                palette().text_muted,
            );
        }
    }
    let last = st.crumbs.len().saturating_sub(1);
    for (i, c) in st.crumbs.iter().enumerate() {
        if st.hot.crumb == Some(i) {
            hot_fill(
                p,
                px_rect(
                    c.x0 - 6.0 * s,
                    top + 4.0 * s,
                    c.x1 + 6.0 * s,
                    bottom - 4.0 * s,
                ),
                st.hot.pressed,
            );
        }
        let color = if i == last {
            palette().text
        } else {
            palette().text_muted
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
                palette().text_muted,
            );
        }
    }
    search_box(p, width, top, bottom, &st.search);
}

/// Folder title and "size • files • folders" line shown above the columns.
#[path = "paint_bars.rs"]
mod bars;
use bars::{search_box, sort_chips};
pub use bars::{status, StatusBar};

pub struct Summary {
    pub title: String,
    pub stats: String,
    /// Grid view: show "Sort by" chips instead of columns.
    pub grid: bool,
    /// Split view: this pane has focus (accent mark on top).
    pub focused: bool,
}

pub fn header(
    p: &mut Painter,
    width: f32,
    height: f32,
    sort: SortKey,
    descending: bool,
    summary: &Summary,
    hot: Option<SortKey>,
) {
    let s = p.scale;
    let c = columns(width, s);
    let fonts = p.fonts;
    let top = (crate::layout::SUMMARY_DIP * s).round();
    p.fill(px_rect(0.0, 0.0, width, top), palette().base);
    if summary.focused {
        p.fill(px_rect(0.0, 0.0, width, 2.0 * s), palette().accent);
    }
    p.text(
        &summary.title,
        &fonts.title,
        px_rect(c.name.0 - 28.0 * s, 8.0 * s, width - 16.0 * s, 30.0 * s),
        palette().text,
    );
    p.text(
        &summary.stats,
        &fonts.header,
        px_rect(
            c.name.0 - 28.0 * s,
            30.0 * s,
            width - 16.0 * s,
            top - 4.0 * s,
        ),
        palette().text_muted,
    );
    p.fill(px_rect(0.0, top, width, height), palette().header_bg);
    p.fill(px_rect(0.0, height - 1.0, width, height), palette().divider);
    let arrow = if descending { " \u{2193}" } else { " \u{2191}" };
    if summary.grid {
        sort_chips(p, top, height, sort, arrow, hot);
        return;
    }
    let cols = [
        ("Name", c.name, SortKey::Name),
        ("Date modified", c.date, SortKey::Modified),
        ("Type", c.kind, SortKey::Type),
        ("Size", c.size, SortKey::Size),
    ];
    for (title, (x0, x1), key) in cols {
        if hot == Some(key) {
            p.fill_round(
                px_rect(x0 - 10.0 * s, top + 3.0 * s, x1, height - 3.0 * s),
                5.0 * s,
                palette().hover,
            );
        }
        let label = if key == sort {
            format!("{title}{arrow}")
        } else {
            title.to_owned()
        };
        let color = if key == sort {
            palette().text
        } else {
            palette().text_muted
        };
        p.text(&label, &fonts.header, px_rect(x0, top, x1, height), color);
    }
}

pub struct RowStyle<'a> {
    pub view: crate::layout::View,
    pub grid: crate::grid::GridGeom,
    pub row_h: f32,
    pub width: f32,
    pub selection: &'a Selection,
    pub hover: Option<usize>,
    /// Folder row under a drag (drop destination).
    pub drop: Option<usize>,
}

pub fn rows(
    p: &mut Painter,
    icons: &IconCache,
    entries: &[FileEntry],
    range: Range<usize>,
    st: &RowStyle,
) {
    if st.view == crate::layout::View::Grid {
        crate::grid::paint_rows(p, icons, entries, range, st);
        return;
    }
    let s = p.scale;
    let c = columns(st.width, s);
    let fonts = p.fonts;
    for i in range {
        let Some(e) = entries.get(i) else { break };
        let top = i as f32 * st.row_h;
        let bottom = top + st.row_h;
        let band = px_rect(6.0 * s, top + 1.5 * s, st.width - 8.0 * s, bottom - 1.5 * s);
        row_band(p, band, i, st);
        if st.selection.contains(i) && st.selection.focus == Some(i) {
            p.fill_round(
                px_rect(6.0 * s, top + 9.0 * s, 9.0 * s, bottom - 9.0 * s),
                1.5 * s,
                palette().accent,
            );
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
            palette().text_muted
        } else {
            palette().text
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
            palette().text_muted,
        );
        p.text(
            &format::type_label(e),
            &fonts.body,
            px_rect(c.kind.0, top, c.kind.1, bottom),
            palette().text_muted,
        );
        p.text(
            &format::size(e),
            &fonts.body_right,
            px_rect(c.size.0, top, c.size.1, bottom),
            palette().text_muted,
        );
    }
}

/// Background of row/tile `i`: drop destination, selection or hover.
pub fn row_band(p: &Painter, band: luna_render::RectF, i: usize, st: &RowStyle) {
    let (pal, s) = (palette(), p.scale);
    let radius = if st.view == crate::layout::View::Grid {
        8.0
    } else {
        6.0
    } * s;
    if st.drop == Some(i) {
        p.fill_round(band, radius, pal.selected);
        let w = 1.5 * s;
        let inset = px_rect(
            band.left + w / 2.0,
            band.top + w / 2.0,
            band.right - w / 2.0,
            band.bottom - w / 2.0,
        );
        p.stroke_round(inset, radius, pal.accent, w);
    } else if st.selection.contains(i) {
        p.fill_round(band, radius, pal.selected);
    } else if st.hover == Some(i) {
        p.fill_round(band, radius, pal.hover);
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
        palette().text_muted,
    );
}

impl RowStyle<'_> {
    /// Virtual row that contains item `i`.
    pub fn row_of(&self, i: usize) -> usize {
        match self.view {
            crate::layout::View::Grid => i / self.grid.cols.max(1),
            crate::layout::View::Details => i,
        }
    }
}
