//! Thin stateful wrapper over a Direct2D device context for one surface update.

use crate::theme::{palette, Fonts};
use luna_render::Color;
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};

/// Maps a UI label to the current language (`None` = keep it).
pub type Translator = fn(&str) -> Option<String>;

thread_local! {
    static TRANSLATE: std::cell::Cell<Option<Translator>> = const { std::cell::Cell::new(None) };
}

/// Sets the hook `Painter::text` runs labels through (`None` = no translation).
pub fn set_translator(t: Option<Translator>) {
    TRANSLATE.with(|c| c.set(t));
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
        let initial = palette().text;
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

    /// Restricts drawing to `rect` until [`Painter::pop_clip`].
    pub fn push_clip(&self, rect: D2D_RECT_F) {
        // SAFETY: Balanced by `pop_clip` within the same draw.
        unsafe {
            self.dc
                .PushAxisAlignedClip(&raw const rect, D2D1_ANTIALIAS_MODE_ALIASED)
        };
    }

    pub fn pop_clip(&self) {
        // SAFETY: Pops the clip pushed by `push_clip`.
        unsafe { self.dc.PopAxisAlignedClip() };
    }

    /// Outline of a rounded rectangle, `width` pixels wide.
    pub fn stroke_round(&self, rect: D2D_RECT_F, radius: f32, color: Color, width: f32) {
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: As in `fill`.
        unsafe {
            self.brush.SetColor(&raw const color);
            self.dc
                .DrawRoundedRectangle(&raw const rr, &self.brush, width, None);
        }
    }

    /// Draws a UI label, translated into the current language.
    pub fn text(&mut self, s: &str, format: &IDWriteTextFormat, rect: D2D_RECT_F, color: Color) {
        match TRANSLATE.with(std::cell::Cell::get).and_then(|t| t(s)) {
            Some(local) => self.text_raw(&local, format, rect, color),
            None => self.text_raw(s, format, rect, color),
        }
    }

    /// Draws text exactly as given (file names, paths and other user content).
    pub fn text_raw(
        &mut self,
        s: &str,
        format: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        color: Color,
    ) {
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

/// Width in pixels of `text` laid out with `format` on a single line.
pub fn measure(
    dwrite: &windows::Win32::Graphics::DirectWrite::IDWriteFactory,
    format: &IDWriteTextFormat,
    text: &str,
) -> Result<f32> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: `wide` outlives the call; unbounded layout box for single-line measurement.
    let layout = unsafe { dwrite.CreateTextLayout(&wide, format, f32::MAX, f32::MAX) }?;
    let mut metrics = windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
    // SAFETY: `metrics` is a local out-parameter.
    unsafe { layout.GetMetrics(&raw mut metrics) }?;
    Ok(metrics.widthIncludingTrailingWhitespace)
}
