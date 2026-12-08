//! Extensions Hub modal overlay UI: list integrated tools, inspect external helper status,
//! toggle enable/disable (`extensions.tsv`), and open any enabled tool directly.

use crate::i18n::ts;
use crate::tool_ui;
use luna_core::extensions::{ExtId, ExtRegistry, ALL_EXTS};
use luna_render::{px_rect, RectF};
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubHit {
    Close,
    Open(ExtId),
    Toggle(ExtId),
}

#[derive(Clone, Default)]
pub struct HubTool {
    pub hover: Option<HubHit>,
}

fn card_rows(w: f32, h: f32, s: f32) -> (RectF, [(ExtId, RectF, RectF, RectF); 4]) {
    let card = tool_ui::card_rect(w, h, s, 660.0, 440.0);
    let mut y = card.top + 86.0 * s;
    let row_h = 74.0 * s;
    let rows = std::array::from_fn(|i| {
        let id = ALL_EXTS[i];
        let row = px_rect(card.left + 16.0 * s, y, card.right - 16.0 * s, y + row_h);
        let toggle = px_rect(
            row.right - 92.0 * s,
            y + 20.0 * s,
            row.right - 12.0 * s,
            y + 52.0 * s,
        );
        let open = px_rect(
            row.right - 178.0 * s,
            y + 20.0 * s,
            row.right - 100.0 * s,
            y + 52.0 * s,
        );
        y += row_h + 8.0 * s;
        (id, row, open, toggle)
    });
    (card, rows)
}

pub fn hit_test(w: f32, h: f32, s: f32, x: f32, y: f32, reg: &ExtRegistry) -> Option<HubHit> {
    let (card, rows) = card_rows(w, h, s);
    if !tool_ui::contains(card, x, y) {
        return None;
    }
    if tool_ui::contains(tool_ui::close_rect(card, s), x, y) {
        return Some(HubHit::Close);
    }
    for (id, _, open, toggle) in rows {
        if tool_ui::contains(toggle, x, y) {
            return Some(HubHit::Toggle(id));
        }
        if reg.is_enabled(id) && tool_ui::contains(open, x, y) {
            return Some(HubHit::Open(id));
        }
    }
    None
}

pub fn paint(p: &mut Painter, w: f32, h: f32, st: &HubTool, reg: &ExtRegistry) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let (card, rows) = card_rows(w, h, s);
    tool_ui::paint_modal_frame(
        p,
        w,
        h,
        card,
        ts("Extensions Hub"),
        "\u{EA86}",
        st.hover == Some(HubHit::Close),
    );

    let has_7z = luna_core::archive::detect_7z().is_some();
    let has_rar = luna_core::archive::detect_rar().is_some();
    let sub = format!(
        "{}: {}/{}  \u{2022}  7-Zip: {}  \u{2022}  WinRAR: {}",
        ts("Enabled"),
        reg.enabled_count(),
        ALL_EXTS.len(),
        if has_7z { "OK" } else { "--" },
        if has_rar { "OK" } else { "--" },
    );
    p.text_raw(
        &sub,
        &fonts.header,
        px_rect(
            card.left + 16.0 * s,
            card.top + 48.0 * s,
            card.right - 16.0 * s,
            card.top + 76.0 * s,
        ),
        pal.text_muted,
    );

    for (id, row, open_r, tog_r) in rows {
        let on = reg.is_enabled(id);
        p.draw_card(row, 8.0 * s, pal.surface, pal.divider);
        p.text_raw(
            id.glyph(),
            &fonts.icons,
            px_rect(
                row.left + 12.0 * s,
                row.top,
                row.left + 44.0 * s,
                row.bottom,
            ),
            if on { pal.accent } else { pal.text_disabled },
        );
        p.text_raw(
            ts(id.title()),
            &fonts.title,
            px_rect(
                row.left + 48.0 * s,
                row.top + 8.0 * s,
                open_r.left - 8.0 * s,
                row.top + 34.0 * s,
            ),
            if on { pal.text } else { pal.text_disabled },
        );
        p.text(
            id.summary(),
            &fonts.header,
            px_rect(
                row.left + 48.0 * s,
                row.top + 36.0 * s,
                open_r.left - 8.0 * s,
                row.bottom - 8.0 * s,
            ),
            pal.text_muted,
        );
        tool_ui::paint_button(
            p,
            open_r,
            ts("Open"),
            true,
            on,
            st.hover == Some(HubHit::Open(id)),
        );
        let t_lbl = if on { ts("Enabled") } else { ts("Disabled") };
        tool_ui::paint_button(
            p,
            tog_r,
            t_lbl,
            false,
            true,
            st.hover == Some(HubHit::Toggle(id)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hub_hits_toggle_and_respects_disabled_open() {
        let mut reg = ExtRegistry::default();
        let (_, rows) = card_rows(1000.0, 700.0, 1.0);
        let (id, _, open_r, tog_r) = rows[0];
        assert_eq!(
            hit_test(1000.0, 700.0, 1.0, tog_r.left + 5.0, tog_r.top + 5.0, &reg),
            Some(HubHit::Toggle(id))
        );
        assert_eq!(
            hit_test(
                1000.0,
                700.0,
                1.0,
                open_r.left + 5.0,
                open_r.top + 5.0,
                &reg
            ),
            Some(HubHit::Open(id))
        );
        reg.toggle(id);
        assert_eq!(
            hit_test(
                1000.0,
                700.0,
                1.0,
                open_r.left + 5.0,
                open_r.top + 5.0,
                &reg
            ),
            None
        );
    }
}
