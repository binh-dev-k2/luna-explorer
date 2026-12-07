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

    /// Atmospheric three-step Fluent elevation shadow behind overlays/menus when effects are on.
    pub fn draw_shadow(&self, rect: D2D_RECT_F, radius: f32) {
        if !crate::palette::effects() {
            return;
        }
        let s = self.scale;
        let sh = palette().shadow;
        if sh.a <= 0.0 {
            return;
        }
        for (px, pt, pb, alpha) in [
            (8.0 * s, 2.0 * s, 14.0 * s, 0.22),
            (4.0 * s, 1.0 * s, 6.0 * s, 0.42),
            (1.5 * s, 0.5 * s, 2.5 * s, 0.65),
        ] {
            let r = D2D_RECT_F {
                left: rect.left - px,
                top: rect.top - pt,
                right: rect.right + px,
                bottom: rect.bottom + pb,
            };
            self.fill_round(
                r,
                radius + px * 0.5,
                Color {
                    a: sh.a * alpha,
                    ..sh
                },
            );
        }
    }

    /// Fluent 2 rounded surface with hairline inner-inset stroke (`1px` subtle specular border).
    pub fn draw_card(&self, rect: D2D_RECT_F, radius: f32, bg: Color, border: Color) {
        self.fill_round(rect, radius, bg);
        let w = 1.0 * self.scale;
        let h = w * 0.5;
        let inset = D2D_RECT_F {
            left: rect.left + h,
            top: rect.top + h,
            right: rect.right - h,
            bottom: rect.bottom - h,
        };
        self.stroke_round(inset, radius, border, w);
    }

    /// Fluent 2 toggle switch (`40x20 DIP` footprint) anchored by right-edge `rx` and vertical center `cy`.
    pub fn draw_toggle(&self, rx: f32, cy: f32, on: bool, hot: bool) {
        self.draw_toggle_t(rx, cy, if on { 1.0 } else { 0.0 }, hot);
    }

    /// Interpolated Fluent 2 toggle switch (`t` in `0.0..=1.0`, supports spring overshoot on thumb).
    pub fn draw_toggle_t(&self, rx: f32, cy: f32, t: f32, hot: bool) {
        let (s, pal) = (self.scale, palette());
        let (w, h) = (40.0 * s, 20.0 * s);
        let r = D2D_RECT_F {
            left: rx - w,
            top: cy - h * 0.5,
            right: rx,
            bottom: cy + h * 0.5,
        };
        let radius = h * 0.5;
        let ct = t.clamp(0.0, 1.0);
        if ct > 0.01 {
            let off_fill = if hot { pal.card_hover } else { pal.card };
            let on_fill = if hot {
                Color {
                    a: 0.88,
                    ..pal.accent
                }
            } else {
                pal.accent
            };
            let track = lerp_color(off_fill, on_fill, ct);
            if ct < 0.99 {
                let border = if hot {
                    pal.text_muted
                } else {
                    pal.stroke_strong
                };
                self.draw_card(r, radius, track, lerp_color(border, pal.transparent, ct));
            } else {
                self.fill_round(r, radius, track);
            }
        } else {
            let fill = if hot { pal.card_hover } else { pal.card };
            let border = if hot {
                pal.text_muted
            } else {
                pal.stroke_strong
            };
            self.draw_card(r, radius, fill, border);
        }
        let thumb_r = if hot { 6.5 * s } else { 5.5 * s };
        let tx_off = r.left + 10.0 * s;
        let tx_on = r.right - 10.0 * s;
        let tx = tx_off + (tx_on - tx_off) * t.clamp(-0.08, 1.08);
        let knob = D2D_RECT_F {
            left: tx - thumb_r,
            top: cy - thumb_r,
            right: tx + thumb_r,
            bottom: cy + thumb_r,
        };
        let off_knob = if hot { pal.text } else { pal.text_muted };
        let on_knob = crate::palette::on_accent(pal.accent);
        self.fill_round(knob, thumb_r, lerp_color(off_knob, on_knob, ct));
    }

    /// Clean soft specular pulse emitted at click origin without distracting rings.
    pub fn draw_ripple(&self, cx: f32, cy: f32, radius: f32, alpha: f32) {
        if radius <= 0.5 || alpha <= 0.005 {
            return;
        }
        let accent = palette().accent;
        let rx = radius * 0.75;
        let rr = D2D_RECT_F {
            left: cx - rx,
            top: cy - rx,
            right: cx + rx,
            bottom: cy + rx,
        };
        self.fill_round(
            rr,
            rx,
            Color {
                a: (alpha * 0.20).min(0.28),
                ..accent
            },
        );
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
        if s.is_empty() || rect.right <= rect.left {
            return;
        }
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

pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}
