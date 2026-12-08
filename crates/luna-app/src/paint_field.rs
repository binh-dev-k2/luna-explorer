//! Single-line Fluent text field rendering helper.

use super::*;

/// Horizontal padding inside a text field.
pub const FIELD_PAD_DIP: f32 = 6.0;

/// A focused single-line text field (Fluent text box): solid fill, hairline border, accent
/// underline, selection band and caret. The caret does not blink, so idle stays at 0% CPU.
pub fn field(p: &mut Painter, r: luna_render::RectF, view: &crate::textfield::FieldView) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    p.fill_round(r, 4.0 * s, pal.overlay_bg);
    let h = 0.5 * s;
    p.stroke_round(
        px_rect(r.left + h, r.top + h, r.right - h, r.bottom - h),
        4.0 * s,
        pal.divider,
        1.0 * s,
    );
    p.fill_round(
        px_rect(
            r.left + 1.0 * s,
            r.bottom - 2.0 * s,
            r.right - 1.0 * s,
            r.bottom,
        ),
        1.0 * s,
        pal.accent,
    );
    let pad = FIELD_PAD_DIP * s;
    p.push_clip(px_rect(
        r.left + pad - 1.0 * s,
        r.top,
        r.right - pad + 1.0 * s,
        r.bottom,
    ));
    let x = r.left + pad - view.shift;
    let (y0, y1) = (r.top + 4.0 * s, r.bottom - 4.0 * s);
    if let Some((a, b)) = view.sel {
        // Text selection needs more contrast than a selected row.
        let band = Color {
            a: 0.45,
            ..pal.accent
        };
        p.fill(px_rect(x + a, y0, x + b, y1), band);
    }
    // A very wide box so the format never trims the text being edited.
    p.text_raw(
        &view.text,
        &fonts.body,
        px_rect(x, r.top, x + 100_000.0, r.bottom),
        pal.text,
    );
    let cx = x + view.caret_x;
    p.fill(
        px_rect(cx, y0 + 1.0 * s, cx + 1.0 * s, y1 - 1.0 * s),
        pal.text,
    );
    p.pop_clip();
}
