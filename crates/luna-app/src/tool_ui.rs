//! Shared modal frame, buttons, checkboxes, chips, and text-field helpers for extension tools.

use crate::i18n::ts;
use crate::textfield::{FieldView, Key, TextField};
use luna_render::{px_rect, rgba, Color, RectF};
use luna_ui::palette::on_accent;
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_BACK, VK_DELETE, VK_END, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB,
};

pub fn card_rect(w: f32, h: f32, s: f32, max_w: f32, max_h: f32) -> RectF {
    let cw = (w - 32.0 * s).min(max_w * s).max(260.0 * s);
    let ch = (h - 32.0 * s).min(max_h * s).max(220.0 * s);
    let x0 = ((w - cw) * 0.5).round();
    let y0 = ((h - ch) * 0.5).round();
    px_rect(x0, y0, x0 + cw, y0 + ch)
}

pub fn close_rect(card: RectF, s: f32) -> RectF {
    px_rect(
        card.right - 38.0 * s,
        card.top + 8.0 * s,
        card.right - 10.0 * s,
        card.top + 36.0 * s,
    )
}

pub fn paint_modal_frame(
    p: &mut Painter,
    w: f32,
    h: f32,
    card: RectF,
    title: &str,
    glyph: &str,
    close_hot: bool,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    p.fill(px_rect(0.0, 0.0, w, h), rgba(0, 0, 0, 0.46));
    let bg = Color {
        a: 1.0,
        ..pal.overlay_bg
    };
    let border = if luna_ui::palette::effects() {
        pal.stroke
    } else {
        pal.divider
    };
    p.draw_card(card, 10.0 * s, bg, border);
    p.text_raw(
        glyph,
        &fonts.icons,
        px_rect(
            card.left + 14.0 * s,
            card.top + 8.0 * s,
            card.left + 38.0 * s,
            card.top + 38.0 * s,
        ),
        pal.accent,
    );
    p.text_raw(
        title,
        &fonts.title,
        px_rect(
            card.left + 42.0 * s,
            card.top + 8.0 * s,
            card.right - 44.0 * s,
            card.top + 38.0 * s,
        ),
        pal.text,
    );
    let cr = close_rect(card, s);
    if close_hot {
        p.fill_round(cr, 6.0 * s, pal.hover);
    }
    p.text_raw("\u{E711}", &fonts.icons, cr, pal.text_muted);
    p.fill(
        px_rect(
            card.left + 12.0 * s,
            card.top + 42.0 * s,
            card.right - 12.0 * s,
            card.top + 43.0 * s,
        ),
        pal.divider,
    );
}

pub fn paint_input_box(
    p: &mut Painter,
    r: RectF,
    view: Option<&FieldView>,
    fallback_text: &str,
    placeholder: &str,
    focused: bool,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    p.draw_card(
        r,
        5.0 * s,
        pal.surface,
        if focused { pal.accent } else { pal.divider },
    );
    if focused {
        p.fill(
            px_rect(
                r.left + 3.0 * s,
                r.bottom - 2.0 * s,
                r.right - 3.0 * s,
                r.bottom,
            ),
            pal.accent,
        );
    }
    let text = view.map_or(fallback_text, |v| v.text.as_str());
    if text.is_empty() && !focused {
        p.text(
            placeholder,
            &fonts.header,
            px_rect(r.left + 7.0 * s, r.top, r.right - 7.0 * s, r.bottom),
            pal.text_disabled,
        );
        return;
    }
    let box_r = px_rect(r.left + 7.0 * s, r.top, r.right - 7.0 * s, r.bottom);
    p.push_clip(box_r);
    let shift = view.map_or(0.0, |v| v.shift);
    if let Some((a, b)) = view.and_then(|v| v.sel) {
        if focused {
            p.fill(
                px_rect(
                    r.left + 7.0 * s + a - shift,
                    r.top + 4.0 * s,
                    r.left + 7.0 * s + b - shift,
                    r.bottom - 4.0 * s,
                ),
                Color {
                    a: 0.4,
                    ..pal.accent
                },
            );
        }
    }
    p.text_raw(
        text,
        &fonts.body,
        px_rect(r.left + 7.0 * s - shift, r.top, r.left + 10_000.0, r.bottom),
        pal.text,
    );
    if focused {
        if let Some(v) = view {
            let cx = r.left + 7.0 * s + v.caret_x - shift;
            p.fill(
                px_rect(cx, r.top + 5.0 * s, cx + 1.2 * s, r.bottom - 5.0 * s),
                pal.text,
            );
        }
    }
    p.pop_clip();
}

pub fn make_views(
    fields: &[TextField],
    avail_widths: &[f32],
    dwrite: &windows::Win32::Graphics::DirectWrite::IDWriteFactory,
    font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) -> Vec<FieldView> {
    fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let avail = avail_widths.get(i).copied().unwrap_or(160.0).max(20.0);
            f.view(avail, |t| luna_ui::measure(dwrite, font, t).unwrap_or(0.0))
        })
        .collect()
}

pub fn paint_button(
    p: &mut Painter,
    r: RectF,
    label: &str,
    primary: bool,
    enabled: bool,
    hot: bool,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let fg = if !enabled {
        p.draw_card(r, 6.0 * s, pal.card, pal.divider);
        pal.text_disabled
    } else if primary {
        p.fill_round(r, 6.0 * s, if hot { pal.accent_border } else { pal.accent });
        on_accent(pal.accent)
    } else {
        p.draw_card(
            r,
            6.0 * s,
            if hot { pal.hover } else { pal.card },
            pal.stroke,
        );
        pal.text
    };
    p.text_raw(
        label,
        &fonts.header,
        px_rect(r.left + 8.0 * s, r.top, r.right - 8.0 * s, r.bottom),
        fg,
    );
}

pub fn paint_checkbox(p: &mut Painter, r: RectF, label: &'static str, checked: bool, hot: bool) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    if hot {
        p.fill_round(r, 5.0 * s, pal.hover);
    }
    let cy = (r.top + r.bottom) * 0.5;
    let bx = px_rect(
        r.left + 4.0 * s,
        cy - 7.0 * s,
        r.left + 18.0 * s,
        cy + 7.0 * s,
    );
    if checked {
        p.fill_round(bx, 3.0 * s, pal.accent);
        p.text_raw(
            "\u{E73E}",
            &fonts.icons,
            px_rect(bx.left - 1.0, bx.top - 1.0, bx.right + 1.0, bx.bottom + 1.0),
            on_accent(pal.accent),
        );
    } else {
        p.draw_card(bx, 3.0 * s, pal.card, pal.stroke);
    }
    p.text_raw(
        ts(label),
        &fonts.header,
        px_rect(r.left + 25.0 * s, r.top, r.right - 4.0 * s, r.bottom),
        pal.text,
    );
}

pub fn contains(r: RectF, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub fn map_vk(vk: VIRTUAL_KEY, ctrl: bool) -> Option<Key> {
    if ctrl {
        return match vk.0 as u8 {
            b'A' => Some(Key::SelectAll),
            b'C' => Some(Key::Copy),
            b'X' => Some(Key::Cut),
            b'V' => Some(Key::Paste),
            _ => None,
        };
    }
    Some(match vk {
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_BACK => Key::Back,
        VK_DELETE => Key::Delete,
        VK_RETURN => Key::Enter,
        VK_TAB => Key::Tab,
        _ => return None,
    })
}
