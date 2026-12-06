//! Layout, hit-testing and Fluent 2 Direct2D rendering for the in-app confirmation modal.

use super::{ConfirmAction, ConfirmBtn, ConfirmDialog, ConfirmMsg};
use luna_render::{px_rect, rgba, Color};
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

const CARD_W: f32 = 440.0;
const CARD_H: f32 = 186.0;
const BTN_W: f32 = 112.0;
const BTN_H: f32 = 32.0;
const PAD: f32 = 22.0;

#[derive(Clone, Copy, Debug)]
pub(super) struct ConfirmLayout {
    pub card: D2D_RECT_F,
    icon: D2D_RECT_F,
    title: D2D_RECT_F,
    msg: D2D_RECT_F,
    hint: D2D_RECT_F,
    pub confirm_btn: D2D_RECT_F,
    pub cancel_btn: D2D_RECT_F,
}

pub(super) fn layout(w: f32, h: f32, s: f32) -> ConfirmLayout {
    let pad = PAD * s;
    let cw = (CARD_W * s).min((w - 32.0 * s).max(280.0 * s));
    let ch = CARD_H * s;
    let left = ((w - cw) * 0.5).max(0.0);
    let top = ((h - ch) * 0.5).max(0.0);
    let right = left + cw;
    let bottom = top + ch;

    let icon_sz = 28.0 * s;
    let icon = px_rect(
        left + pad,
        top + pad,
        left + pad + icon_sz,
        top + pad + icon_sz,
    );
    let title = px_rect(
        icon.right + 10.0 * s,
        top + pad,
        right - pad,
        top + pad + icon_sz,
    );
    let msg = px_rect(
        left + pad,
        top + pad + 40.0 * s,
        right - pad,
        top + pad + 66.0 * s,
    );
    let hint = px_rect(
        left + pad,
        top + pad + 68.0 * s,
        right - pad,
        top + pad + 90.0 * s,
    );

    let (bw, bh, gap) = (BTN_W * s, BTN_H * s, 10.0 * s);
    let btn_b = bottom - pad;
    let btn_t = btn_b - bh;
    let cancel_btn = px_rect(right - pad - bw, btn_t, right - pad, btn_b);
    let confirm_btn = px_rect(
        cancel_btn.left - gap - bw,
        btn_t,
        cancel_btn.left - gap,
        btn_b,
    );

    ConfirmLayout {
        card: px_rect(left, top, right, bottom),
        icon,
        title,
        msg,
        hint,
        confirm_btn,
        cancel_btn,
    }
}

pub(super) fn in_rect(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

pub(super) fn hit_btn(l: &ConfirmLayout, x: f32, y: f32) -> Option<ConfirmBtn> {
    if in_rect(l.confirm_btn, x, y) {
        Some(ConfirmBtn::Confirm)
    } else if in_rect(l.cancel_btn, x, y) {
        Some(ConfirmBtn::Cancel)
    } else {
        None
    }
}

pub(super) fn draw_dialog(
    p: &mut Painter,
    dlg: &ConfirmDialog,
    l: &ConfirmLayout,
    w: f32,
    h: f32,
    s: f32,
) {
    let pal = palette();
    p.fill(px_rect(0.0, 0.0, w, h), rgba(0, 0, 0, 0.50));
    p.draw_shadow(l.card, 12.0 * s);
    let border = if luna_ui::palette::effects() {
        pal.stroke
    } else {
        pal.divider
    };
    p.draw_card(l.card, 12.0 * s, pal.overlay_bg, border);

    let use_accent = matches!(
        dlg.action,
        ConfirmAction::Elevate(_) | ConfirmAction::RecycleFiles(_) | ConfirmAction::RepairHelpers
    );
    let tint = if use_accent { pal.accent } else { pal.danger };
    let icon_bg = Color { a: 0.16, ..tint };
    p.fill_round(l.icon, 6.0 * s, icon_bg);
    let glyph = match dlg.action {
        ConfirmAction::Elevate(_) => "\u{EA18}",
        ConfirmAction::RecycleFiles(_) => "\u{E74D}",
        ConfirmAction::RepairHelpers => "\u{E896}",
        _ => "\u{E7BA}",
    };
    p.text_raw(glyph, &p.fonts.icons, l.icon, tint);
    p.text(dlg.title, &p.fonts.title, l.title, pal.text);
    match &dlg.message {
        ConfirmMsg::Raw(text) => p.text_raw(text, &p.fonts.body, l.msg, pal.text),
        ConfirmMsg::Key(key) => p.text(key, &p.fonts.body, l.msg, pal.text),
    }
    p.text(dlg.hint, &p.fonts.body, l.hint, pal.text_muted);

    let hot_confirm = dlg.hot == Some(ConfirmBtn::Confirm);
    let confirm_bg = match (use_accent, hot_confirm) {
        (true, true) => Color {
            a: 0.85,
            ..pal.accent
        },
        (true, false) => pal.accent,
        (false, true) => rgba(216, 56, 41, 1.0),
        (false, false) => rgba(196, 43, 28, 1.0),
    };
    p.fill_round(l.confirm_btn, 6.0 * s, confirm_bg);
    if dlg.focus == ConfirmBtn::Confirm {
        p.stroke_round(l.confirm_btn, 6.0 * s, pal.text, 1.5 * s);
    }
    let confirm_fg = if use_accent {
        luna_ui::palette::on_accent(pal.accent)
    } else {
        rgba(255, 255, 255, 0.98)
    };
    p.text(
        dlg.confirm_label,
        &p.fonts.header_center,
        l.confirm_btn,
        confirm_fg,
    );

    let cancel_bg = if dlg.hot == Some(ConfirmBtn::Cancel) {
        pal.card_hover
    } else {
        pal.card
    };
    let cancel_border = if dlg.focus == ConfirmBtn::Cancel {
        pal.accent
    } else {
        pal.divider
    };
    let cancel_w = if dlg.focus == ConfirmBtn::Cancel {
        1.5 * s
    } else {
        1.0 * s
    };
    p.fill_round(l.cancel_btn, 6.0 * s, cancel_bg);
    p.stroke_round(l.cancel_btn, 6.0 * s, cancel_border, cancel_w);
    p.text("Cancel", &p.fonts.header_center, l.cancel_btn, pal.text);
}
