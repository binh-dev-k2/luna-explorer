//! Row and control painting widgets for the Settings modal.

use super::settings_paint::SettingsAnim;
use super::{seg_width_dip, selected, Choice, ControlKind};
use crate::display::Display;
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

fn toggle_idx(c: Choice) -> Option<usize> {
    match c {
        Choice::VisualEffects(_) => Some(0),
        Choice::SmoothScroll(_) => Some(1),
        Choice::Hidden(_) => Some(2),
        Choice::Extensions(_) => Some(3),
        Choice::Thumbnails(_) => Some(4),
        Choice::SearchIndex(_) => Some(5),
        Choice::Autostart(_) => Some(6),
        Choice::ConfirmRecycle(_) => Some(7),
        _ => None,
    }
}

fn seg_pos(opts: &[(Choice, &str)], d: &Display, anim: Option<&SettingsAnim>) -> f32 {
    if let Some(a) = anim {
        match opts.first().map(|o| o.0) {
            Some(Choice::Theme(_)) if a.seg_theme.is_some() => return a.seg_theme.unwrap_or(0.0),
            Some(Choice::Language(_)) if a.seg_lang.is_some() => return a.seg_lang.unwrap_or(0.0),
            Some(Choice::Density(_)) if a.seg_density.is_some() => {
                return a.seg_density.unwrap_or(1.0);
            }
            Some(Choice::View(_)) if a.seg_view.is_some() => return a.seg_view.unwrap_or(0.0),
            _ => {}
        }
    }
    opts.iter().position(|(c, _)| selected(*c, d)).unwrap_or(0) as f32
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_row(
    p: &mut Painter,
    row: &super::RowView,
    divider: bool,
    slide_dy: f32,
    d: &Display,
    hot: Option<Choice>,
    anim: Option<&SettingsAnim>,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let (rx0, ry0, rx1, ry1) = (
        row.rect.0,
        row.rect.1 + slide_dy,
        row.rect.2,
        row.rect.3 + slide_dy,
    );
    if divider {
        p.fill(
            px_rect(rx0 + 14.0 * s, ry0, rx1 - 14.0 * s, ry0 + 1.0),
            pal.divider,
        );
    }
    let text_right = match row.control {
        ControlKind::Toggle { .. } | ControlKind::Button { .. } => rx1 - 118.0 * s,
        ControlKind::ReorderToggle { .. } => rx1 - 150.0 * s,
        ControlKind::HotkeyBox { .. } => rx1 - 246.0 * s,
        ControlKind::Segmented(opts) => {
            rx1 - opts.len() as f32 * seg_width_dip(opts) * s - 28.0 * s
        }
    };
    let label_r = px_rect(rx0 + 16.0 * s, ry0 + 8.0 * s, text_right, ry0 + 27.0 * s);
    if row.label_raw {
        p.text_raw(&row.label, &fonts.body, label_r, pal.text);
    } else {
        p.text(&row.label, &fonts.body, label_r, pal.text);
    }
    let hint_r = px_rect(rx0 + 16.0 * s, ry0 + 28.0 * s, text_right, ry1 - 6.0 * s);
    if row.hint_raw {
        p.text_raw(&row.hint, &fonts.caption_left, hint_r, pal.text_muted);
    } else {
        p.text(&row.hint, &fonts.caption_left, hint_r, pal.text_muted);
    }
    match &row.control {
        ControlKind::Toggle { on, choice } => {
            paint_toggle(p, rx1 - 16.0 * s, ry0, ry1, *on, *choice, hot, anim);
        }
        ControlKind::ReorderToggle {
            on,
            toggle,
            up,
            can_up,
        } => {
            if *can_up {
                let ur = px_rect(
                    rx1 - 146.0 * s,
                    ry0 + 12.0 * s,
                    rx1 - 112.0 * s,
                    ry1 - 12.0 * s,
                );
                let bg = if hot == Some(*up) {
                    pal.card_hover
                } else {
                    pal.overlay_rail
                };
                p.draw_card(ur, 5.0 * s, bg, pal.stroke);
                p.text_raw("\u{E74A}", &fonts.icons, ur, pal.text);
            }
            paint_toggle(p, rx1 - 16.0 * s, ry0, ry1, *on, *toggle, hot, anim);
        }
        ControlKind::Segmented(opts) => {
            let sw = seg_width_dip(opts) * s;
            let capsule_x0 = rx1 - 16.0 * s - opts.len() as f32 * sw;
            let capsule = px_rect(capsule_x0, ry0 + 9.0 * s, rx1 - 16.0 * s, ry1 - 9.0 * s);
            p.draw_card(capsule, 6.0 * s, pal.overlay_rail, pal.stroke);
            let pos = seg_pos(opts, d, anim);
            let ga = capsule_x0 + pos * sw + 2.0 * s;
            let gb = ga + sw - 4.0 * s;
            let gr = px_rect(ga, capsule.top + 2.0 * s, gb, capsule.bottom - 2.0 * s);
            p.draw_card(gr, 4.5 * s, pal.card_hover, pal.stroke_strong);
            p.fill_round(
                px_rect(ga + 12.0 * s, gr.bottom - 2.0 * s, gb - 12.0 * s, gr.bottom),
                1.0 * s,
                pal.accent,
            );
            for (si, &(choice, label)) in opts.iter().enumerate() {
                let sa = capsule_x0 + si as f32 * sw + 2.0 * s;
                let sb = sa + sw - 4.0 * s;
                let sr = px_rect(sa, capsule.top + 2.0 * s, sb, capsule.bottom - 2.0 * s);
                let is_on = selected(choice, d);
                if !is_on && hot == Some(choice) {
                    p.fill_round(sr, 4.5 * s, pal.hover);
                }
                p.text(
                    label,
                    &fonts.header_center,
                    px_rect(sa, sr.top, sb, sr.bottom - 2.5 * s),
                    if is_on { pal.text } else { pal.text_muted },
                );
            }
        }
        ControlKind::Button { choice, label } => {
            let br = px_rect(
                rx1 - 104.0 * s,
                ry0 + 11.0 * s,
                rx1 - 16.0 * s,
                ry1 - 11.0 * s,
            );
            let active = selected(*choice, d);
            let bg = if active {
                pal.accent
            } else if hot == Some(*choice) {
                pal.card_hover
            } else {
                pal.card
            };
            p.draw_card(br, 5.0 * s, bg, pal.stroke);
            let fg = if active {
                luna_ui::palette::on_accent(pal.accent)
            } else {
                pal.text
            };
            p.text(label, &fonts.header_center, br, fg);
        }
        ControlKind::HotkeyBox {
            text,
            recording,
            reset,
        } => {
            let hb = px_rect(
                rx1 - 240.0 * s,
                ry0 + 11.0 * s,
                rx1 - 112.0 * s,
                ry1 - 11.0 * s,
            );
            let bg = if *recording {
                pal.selected
            } else if hot == Some(Choice::RecordHotkey) {
                pal.card_hover
            } else {
                pal.overlay_rail
            };
            let stroke = if *recording { pal.accent } else { pal.stroke };
            p.draw_card(hb, 5.0 * s, bg, stroke);
            if *recording {
                p.text("Press keys\u{2026}", &fonts.header_center, hb, pal.text);
            } else {
                p.text_raw(text, &fonts.header_center, hb, pal.text);
            }
            let rb = px_rect(
                rx1 - 104.0 * s,
                ry0 + 11.0 * s,
                rx1 - 16.0 * s,
                ry1 - 11.0 * s,
            );
            let rbg = if hot == Some(*reset) {
                pal.card_hover
            } else {
                pal.card
            };
            p.draw_card(rb, 5.0 * s, rbg, pal.stroke);
            p.text("Reset", &fonts.header_center, rb, pal.text);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_toggle(
    p: &mut Painter,
    rx: f32,
    ry0: f32,
    ry1: f32,
    on: bool,
    choice: Choice,
    hot: Option<Choice>,
    anim: Option<&SettingsAnim>,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let cy = (ry0 + ry1) * 0.5;
    let t = anim
        .and_then(|a| toggle_idx(choice).map(|i| a.toggle_t[i]))
        .unwrap_or(if on { 1.0 } else { 0.0 });
    p.text(
        if on { "On" } else { "Off" },
        &fonts.body_right,
        px_rect(rx - 96.0 * s, ry0, rx - 48.0 * s, ry1),
        if on { pal.text } else { pal.text_muted },
    );
    p.draw_toggle_t(rx, cy, t, hot == Some(choice));
}
