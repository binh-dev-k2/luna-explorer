//! Layout, hit-testing and Fluent 2 Direct2D rendering for the Copy/Move conflict modal.

use super::{ConflictHit, ConflictModal};
use luna_core::format::{bytes, filetime};
use luna_render::{px_rect, rgba, Color};
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

const CARD_W: f32 = 540.0;
const CARD_H: f32 = 290.0;
const PAD: f32 = 22.0;

#[derive(Clone, Copy)]
pub(super) struct ConflictLayout {
    card: D2D_RECT_F,
    title: D2D_RECT_F,
    sub: D2D_RECT_F,
    src_box: D2D_RECT_F,
    dst_box: D2D_RECT_F,
    pub apply_box: D2D_RECT_F,
    apply_check: D2D_RECT_F,
    pub replace_btn: D2D_RECT_F,
    pub skip_btn: D2D_RECT_F,
    pub keep_btn: D2D_RECT_F,
    pub cancel_btn: D2D_RECT_F,
}

fn unix_to_ft(sec: u64) -> u64 {
    if sec == 0 {
        0
    } else {
        (sec.saturating_add(11_644_473_600)).saturating_mul(10_000_000)
    }
}

pub(super) fn layout(w: f32, h: f32, s: f32, no_recycle_bin: bool) -> ConflictLayout {
    let pad = PAD * s;
    let cw = (CARD_W * s).min((w - 32.0 * s).max(320.0 * s));
    let ch = CARD_H * s;
    let left = ((w - cw) * 0.5).max(0.0);
    let top = ((h - ch) * 0.5).max(0.0);
    let right = left + cw;
    let bottom = top + ch;

    let title = px_rect(left + pad, top + pad, right - pad, top + pad + 26.0 * s);
    let sub = px_rect(
        left + pad,
        title.bottom + 4.0 * s,
        right - pad,
        title.bottom + 24.0 * s,
    );
    let col_w = (cw - pad * 2.0 - 10.0 * s) * 0.5;
    let box_t = sub.bottom + 12.0 * s;
    let box_b = box_t + 88.0 * s;
    let src_box = px_rect(left + pad, box_t, left + pad + col_w, box_b);
    let dst_box = px_rect(src_box.right + 10.0 * s, box_t, right - pad, box_b);

    let apply_t = box_b + 14.0 * s;
    let apply_check = px_rect(
        left + pad,
        apply_t + 2.0 * s,
        left + pad + 18.0 * s,
        apply_t + 20.0 * s,
    );
    let apply_box = px_rect(left + pad, apply_t, right - pad, apply_t + 24.0 * s);

    let bh = 32.0 * s;
    let gap = 8.0 * s;
    let btn_b = bottom - pad;
    let btn_t = btn_b - bh;
    let (replace_btn, skip_btn, keep_btn, cancel_btn) = if no_recycle_bin {
        let bw = ((cw - pad * 2.0 - gap * 2.0) / 3.0).floor();
        let r = px_rect(left + pad, btn_t, left + pad + bw, btn_b);
        let sk = px_rect(r.right + gap, btn_t, r.right + gap + bw, btn_b);
        let c = px_rect(sk.right + gap, btn_t, right - pad, btn_b);
        (r, sk, px_rect(0.0, 0.0, 0.0, 0.0), c)
    } else {
        let bw = ((cw - pad * 2.0 - gap * 3.0) / 4.0).floor();
        let r = px_rect(left + pad, btn_t, left + pad + bw, btn_b);
        let sk = px_rect(r.right + gap, btn_t, r.right + gap + bw, btn_b);
        let k = px_rect(sk.right + gap, btn_t, sk.right + gap + bw, btn_b);
        let c = px_rect(k.right + gap, btn_t, right - pad, btn_b);
        (r, sk, k, c)
    };

    ConflictLayout {
        card: px_rect(left, top, right, bottom),
        title,
        sub,
        src_box,
        dst_box,
        apply_box,
        apply_check,
        replace_btn,
        skip_btn,
        keep_btn,
        cancel_btn,
    }
}

fn in_rect(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    r.right > r.left && x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

pub(super) fn hit(l: &ConflictLayout, x: f32, y: f32) -> Option<ConflictHit> {
    if in_rect(l.replace_btn, x, y) {
        Some(ConflictHit::Replace)
    } else if in_rect(l.skip_btn, x, y) {
        Some(ConflictHit::Skip)
    } else if in_rect(l.keep_btn, x, y) {
        Some(ConflictHit::KeepBoth)
    } else if in_rect(l.cancel_btn, x, y) {
        Some(ConflictHit::Cancel)
    } else if in_rect(l.apply_box, x, y) {
        Some(ConflictHit::ApplyAll)
    } else {
        None
    }
}

fn draw_side(p: &mut Painter, r: D2D_RECT_F, heading: &str, size: u64, mtime: u64, s: f32) {
    let pal = palette();
    p.draw_card(r, 8.0 * s, pal.card, pal.divider);
    let pad = 10.0 * s;
    p.text(
        heading,
        &p.fonts.header,
        px_rect(
            r.left + pad,
            r.top + 8.0 * s,
            r.right - pad,
            r.top + 28.0 * s,
        ),
        pal.text,
    );
    let sz_txt = format!("{}: {}", crate::i18n::ts("Size"), bytes(size));
    let dt_str = filetime(unix_to_ft(mtime));
    let dt_txt = format!(
        "{}: {}",
        crate::i18n::ts("Modified"),
        if dt_str.is_empty() { "-" } else { &dt_str }
    );
    p.text_raw(
        &sz_txt,
        &p.fonts.body,
        px_rect(
            r.left + pad,
            r.top + 34.0 * s,
            r.right - pad,
            r.top + 54.0 * s,
        ),
        pal.text_muted,
    );
    p.text_raw(
        &dt_txt,
        &p.fonts.body,
        px_rect(
            r.left + pad,
            r.top + 56.0 * s,
            r.right - pad,
            r.top + 78.0 * s,
        ),
        pal.text_muted,
    );
}

pub(super) fn draw(p: &mut Painter, dlg: &ConflictModal, w: f32, h: f32) {
    let s = p.scale;
    let no_bin = dlg.info.no_recycle_bin;
    let l = layout(w, h, s, no_bin);
    let pal = palette();
    p.fill(px_rect(0.0, 0.0, w, h), rgba(0, 0, 0, 0.50));
    p.draw_shadow(l.card, 12.0 * s);
    let border = if luna_ui::palette::effects() {
        pal.stroke
    } else {
        pal.divider
    };
    p.draw_card(l.card, 12.0 * s, pal.overlay_bg, border);

    let title = if no_bin {
        "Drive has no Recycle Bin"
    } else {
        "Replace or skip file?"
    };
    p.text(title, &p.fonts.title, l.title, pal.text);
    let sub_lead = crate::i18n::ts(if no_bin {
        "Delete permanently and replace"
    } else {
        "Destination already has"
    });
    let sub_txt = format!("{sub_lead} \u{201C}{}\u{201D}", dlg.info.name);
    p.text_raw(&sub_txt, &p.fonts.body, l.sub, pal.text_muted);

    draw_side(
        p,
        l.src_box,
        "New file (source)",
        dlg.info.src_size,
        dlg.info.src_mtime,
        s,
    );
    draw_side(
        p,
        l.dst_box,
        "Existing file (destination)",
        dlg.info.dst_size,
        dlg.info.dst_mtime,
        s,
    );

    if dlg.apply_all {
        p.fill_round(l.apply_check, 4.0 * s, pal.accent);
        p.text_raw(
            "\u{E73E}",
            &p.fonts.icons,
            l.apply_check,
            luna_ui::palette::on_accent(pal.accent),
        );
    } else {
        let cb_border =
            if dlg.hot == Some(ConflictHit::ApplyAll) || dlg.focus == ConflictHit::ApplyAll {
                pal.accent
            } else {
                pal.divider
            };
        p.fill_round(l.apply_check, 4.0 * s, pal.card);
        p.stroke_round(l.apply_check, 4.0 * s, cb_border, 1.2 * s);
    }
    p.text(
        "Apply to all remaining items",
        &p.fonts.body,
        px_rect(
            l.apply_check.right + 8.0 * s,
            l.apply_box.top,
            l.apply_box.right,
            l.apply_box.bottom,
        ),
        pal.text,
    );

    let btns: &[(ConflictHit, D2D_RECT_F, &str, bool)] = if no_bin {
        &[
            (
                ConflictHit::Replace,
                l.replace_btn,
                "Replace permanently",
                false,
            ),
            (ConflictHit::Skip, l.skip_btn, "Skip", false),
            (ConflictHit::Cancel, l.cancel_btn, "Cancel", true),
        ]
    } else {
        &[
            (ConflictHit::Replace, l.replace_btn, "Replace", false),
            (ConflictHit::Skip, l.skip_btn, "Skip", false),
            (ConflictHit::KeepBoth, l.keep_btn, "Keep both", true),
            (ConflictHit::Cancel, l.cancel_btn, "Cancel", false),
        ]
    };
    for &(id, rect, label, primary) in btns {
        let hot = dlg.hot == Some(id);
        let focused = dlg.focus == id;
        let bg = match (primary, hot) {
            (true, true) => Color {
                a: 0.85,
                ..pal.accent
            },
            (true, false) => pal.accent,
            (false, true) => pal.card_hover,
            (false, false) => pal.card,
        };
        p.fill_round(rect, 6.0 * s, bg);
        if focused || !primary {
            p.stroke_round(
                rect,
                6.0 * s,
                if focused { pal.accent } else { pal.divider },
                if focused { 1.5 * s } else { 1.0 * s },
            );
        }
        let fg = if primary {
            luna_ui::palette::on_accent(pal.accent)
        } else {
            pal.text
        };
        p.text(label, &p.fonts.header_center, rect, fg);
    }
}
