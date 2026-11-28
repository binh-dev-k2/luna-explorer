//! Direct2D painting for list rows, header, scrollbar thumb and debug overlay.

use std::ops::Range;

use crate::data;
use crate::theme::{Fonts, PALETTE};
use luna_render::{px_rect, Color};
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1SolidColorBrush, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};

/// Column x-ranges in physical pixels for a given list width and DPI scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    pub icon_x: f32,
    pub name: (f32, f32),
    pub date: (f32, f32),
    pub kind: (f32, f32),
    pub size: (f32, f32),
}

pub fn columns(width: f32, s: f32) -> Columns {
    let size_end = width - 22.0 * s;
    let size_start = size_end - 110.0 * s;
    let kind_start = size_start - 140.0 * s;
    let date_start = kind_start - 160.0 * s;
    let name_start = 42.0 * s;
    Columns {
        icon_x: 14.0 * s,
        name: (name_start, (date_start - 12.0 * s).max(name_start)),
        date: (date_start.max(name_start), kind_start - 10.0 * s),
        kind: (kind_start.max(name_start), size_start - 10.0 * s),
        size: (size_start.max(name_start), size_end),
    }
}

/// Reusable drawing state for one Direct2D update.
pub struct Painter<'a> {
    pub dc: &'a ID2D1DeviceContext,
    pub brush: ID2D1SolidColorBrush,
    pub fonts: &'a Fonts,
    pub scale: f32,
    utf16: Vec<u16>,
}

impl<'a> Painter<'a> {
    pub fn new(dc: &'a ID2D1DeviceContext, fonts: &'a Fonts, scale: f32) -> Result<Self> {
        // SAFETY: `dc` is valid for the current BeginDraw/EndDraw scope.
        let initial = PALETTE.text;
        let brush = unsafe { dc.CreateSolidColorBrush(&raw const initial, None) }?;
        Ok(Self {
            dc,
            brush,
            fonts,
            scale,
            utf16: Vec::with_capacity(64),
        })
    }

    pub fn fill(&self, rect: D2D_RECT_F, color: Color) {
        // SAFETY: Brush and context belong to the same device and are alive.
        unsafe {
            self.brush.SetColor(&raw const color);
            self.dc.FillRectangle(&raw const rect, &self.brush);
        }
    }

    pub fn fill_round(&self, rect: D2D_RECT_F, radius: f32, color: Color) {
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: As in `fill`.
        unsafe {
            self.brush.SetColor(&raw const color);
            self.dc.FillRoundedRectangle(&raw const rr, &self.brush);
        }
    }

    pub fn text(&mut self, s: &str, format: &IDWriteTextFormat, rect: D2D_RECT_F, color: Color) {
        if s.is_empty() || rect.right <= rect.left {
            return;
        }
        self.utf16.clear();
        self.utf16.extend(s.encode_utf16());
        // SAFETY: `utf16` outlives the call; format, brush and context are alive.
        unsafe {
            self.brush.SetColor(&raw const color);
            self.dc.DrawText(
                &self.utf16,
                format,
                &raw const rect,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

/// Paints rows `range` into the virtual list surface (row `i` lives at `y = i * row_h`).
pub fn rows(
    p: &mut Painter,
    range: Range<usize>,
    row_h: f32,
    width: f32,
    selected: Option<usize>,
    hover: Option<usize>,
) {
    let s = p.scale;
    let cols = columns(width, s);
    for i in range {
        let top = i as f32 * row_h;
        let bottom = top + row_h;
        let full = px_rect(0.0, top, width, bottom);
        if selected == Some(i) {
            p.fill_round(
                px_rect(4.0 * s, top + 1.0, width - 4.0 * s, bottom - 1.0),
                5.0 * s,
                PALETTE.selected,
            );
            p.fill_round(
                px_rect(4.0 * s, top + 6.0 * s, 7.0 * s, bottom - 6.0 * s),
                1.5 * s,
                PALETTE.selected_edge,
            );
        } else if hover == Some(i) {
            p.fill_round(
                px_rect(4.0 * s, top + 1.0, width - 4.0 * s, bottom - 1.0),
                5.0 * s,
                PALETTE.hover,
            );
        } else if i % 2 == 1 {
            p.fill(full, PALETTE.row_alt);
        }
        let r = data::row(i);
        let (ir, ig, ib) = r.icon;
        let icon = 16.0 * s;
        let iy = top + (row_h - icon) / 2.0;
        let radius = if r.is_folder { 3.0 * s } else { 2.0 * s };
        p.fill_round(
            px_rect(cols.icon_x, iy, cols.icon_x + icon, iy + icon),
            radius,
            luna_render::rgba(ir, ig, ib, 0.95),
        );
        let fonts = p.fonts;
        p.text(
            &r.name,
            &fonts.body,
            px_rect(cols.name.0, top, cols.name.1, bottom),
            PALETTE.text,
        );
        p.text(
            &r.date,
            &fonts.body,
            px_rect(cols.date.0, top, cols.date.1, bottom),
            PALETTE.text_muted,
        );
        p.text(
            r.kind,
            &fonts.body,
            px_rect(cols.kind.0, top, cols.kind.1, bottom),
            PALETTE.text_muted,
        );
        p.text(
            &r.size,
            &fonts.body_right,
            px_rect(cols.size.0, top, cols.size.1, bottom),
            PALETTE.text_muted,
        );
    }
}

/// Paints the column header strip.
pub fn header(p: &mut Painter, width: f32, height: f32) {
    let s = p.scale;
    let cols = columns(width, s);
    p.fill(px_rect(0.0, 0.0, width, height), PALETTE.header_bg);
    p.fill(px_rect(0.0, height - 1.0, width, height), PALETTE.divider);
    let fonts = p.fonts;
    let titles = [
        ("Name", cols.name),
        ("Date modified", cols.date),
        ("Type", cols.kind),
        ("Size", cols.size),
    ];
    for (title, (x0, x1)) in titles {
        p.text(
            title,
            &fonts.header,
            px_rect(x0, 0.0, x1, height),
            PALETTE.text_muted,
        );
    }
}

/// Paints the scrollbar thumb filling its own small surface.
pub fn thumb(p: &Painter, w: f32, h: f32) {
    p.fill_round(px_rect(0.0, 0.0, w, h), w / 2.0, PALETTE.thumb);
}

/// Paints the F12 debug overlay with one line per entry.
pub fn overlay(p: &mut Painter, w: f32, h: f32, lines: &[String]) {
    let s = p.scale;
    p.fill_round(px_rect(0.0, 0.0, w, h), 8.0 * s, PALETTE.overlay_bg);
    let line_h = 18.0 * s;
    let fonts = p.fonts;
    for (i, line) in lines.iter().enumerate() {
        let top = 8.0 * s + i as f32 * line_h;
        p.text(
            line,
            &fonts.mono,
            px_rect(12.0 * s, top, w - 8.0 * s, top + line_h),
            PALETTE.text,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::columns;

    #[test]
    fn columns_are_ordered_and_inside_width() {
        for (w, s) in [(1200.0, 1.0), (1800.0, 1.5), (300.0, 1.0)] {
            let c = columns(w, s);
            assert!(c.name.0 <= c.name.1);
            assert!(c.size.1 <= w);
            assert!(c.date.0 >= c.name.0);
            assert!(c.kind.0 >= c.date.0 || w < 600.0);
        }
    }
}
