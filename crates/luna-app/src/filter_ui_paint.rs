//! Filter popover painting helpers.

use super::*;
use luna_render::Color;

#[allow(clippy::too_many_arguments)]
pub fn paint(
    p: &mut Painter,
    w: f32,
    h: f32,
    pop: &FilterPopup,
    rows: &[FilterRow],
    spec: &FilterSpec,
    can_save: bool,
    folder_saved: bool,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let bg = Color {
        a: 1.0,
        ..pal.overlay_bg
    };
    let border = if luna_ui::palette::effects() {
        pal.stroke
    } else {
        pal.divider
    };
    p.draw_card(px_rect(0.0, 0.0, w, h), 8.0 * s, bg, border);
    paint_tabs(p, w, pop, spec);
    let list_top = (PAD_DIP + TAB_H_DIP + 4.0) * s;
    let list_h = list_height(rows.len(), s);
    let list_bot = list_top + list_h;
    p.push_clip(px_rect(4.0 * s, list_top, w - 4.0 * s, list_bot));
    if rows.is_empty() {
        p.text(
            ts("No files"),
            &fonts.body,
            px_rect(12.0 * s, list_top, w - 12.0 * s, list_bot),
            pal.text_muted,
        );
    } else {
        let rh = ROW_H_DIP * s;
        let first = (pop.scroll / rh).floor().max(0.0) as usize;
        let vis = (list_h / rh).ceil() as usize + 2;
        for (i, row) in rows.iter().enumerate().skip(first).take(vis) {
            let top = list_top + i as f32 * rh - pop.scroll;
            let bot = top + rh;
            paint_row(p, w, top, bot, i, row, pop.hover, spec);
        }
    }
    p.pop_clip();
    paint_scrollbar(p, w, list_top, list_h, rows.len(), pop.scroll);
    paint_footer(
        p,
        w,
        list_bot,
        pop.hover,
        spec.is_empty(),
        can_save,
        folder_saved || pop.saved_flash,
    );
}

fn paint_tabs(p: &mut Painter, w: f32, pop: &FilterPopup, spec: &FilterSpec) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let top = PAD_DIP * s;
    let bot = top + TAB_H_DIP * s;
    let mid = w * 0.5;
    let cat_lbl = if spec.categories.is_empty() {
        ts("Category").to_owned()
    } else {
        format!("{} ({})", ts("Category"), spec.categories.len())
    };
    let type_lbl = if spec.extensions.is_empty() {
        ts("Type").to_owned()
    } else {
        format!("{} ({})", ts("Type"), spec.extensions.len())
    };
    for (idx, (tab, lbl, x0, x1)) in [
        (FilterTab::Category, cat_lbl, 8.0 * s, mid - 2.0 * s),
        (FilterTab::Type, type_lbl, mid + 2.0 * s, w - 8.0 * s),
    ]
    .into_iter()
    .enumerate()
    {
        let _ = idx;
        let active = pop.tab == tab;
        if pop.hover == Some(FilterHit::Tab(tab)) && !active {
            p.fill_round(
                px_rect(x0, top + 2.0 * s, x1, bot - 4.0 * s),
                5.0 * s,
                pal.hover,
            );
        }
        p.text_raw(
            &lbl,
            &fonts.header,
            px_rect(x0 + 8.0 * s, top, x1 - 8.0 * s, bot - 3.0 * s),
            if active { pal.text } else { pal.text_muted },
        );
        if active {
            p.fill_round(
                px_rect(x0 + 12.0 * s, bot - 3.0 * s, x1 - 12.0 * s, bot - 1.0 * s),
                1.0 * s,
                pal.accent,
            );
        }
    }
    p.fill(px_rect(8.0 * s, bot, w - 8.0 * s, bot + 1.0), pal.divider);
}

#[allow(clippy::too_many_arguments)]
fn paint_row(
    p: &mut Painter,
    w: f32,
    top: f32,
    bot: f32,
    idx: usize,
    row: &FilterRow,
    hover: Option<FilterHit>,
    spec: &FilterSpec,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let (hit, checked, label, count) = match row {
        FilterRow::All(n) => (
            FilterHit::AllCategories,
            spec.categories.is_empty(),
            format!("{} ({n})", ts("All Categories")),
            None,
        ),
        FilterRow::Category {
            cat,
            count,
            checked,
        } => (
            FilterHit::Category(*cat),
            *checked,
            format!("{} ({count})", ts(cat.label())),
            Some(*count),
        ),
        FilterRow::Extension {
            ext,
            count,
            checked,
        } => {
            let name = if ext.is_empty() {
                ts("(No extension)").to_owned()
            } else {
                format!(".{ext}")
            };
            (
                FilterHit::Extension(idx),
                *checked,
                format!("{name} ({count})"),
                Some(*count),
            )
        }
    };
    if hover == Some(hit) {
        p.fill_round(
            px_rect(6.0 * s, top + 1.0, w - 10.0 * s, bot - 1.0),
            5.0 * s,
            pal.hover,
        );
    }
    let cy = (top + bot) * 0.5;
    let bx = px_rect(12.0 * s, cy - 7.0 * s, 26.0 * s, cy + 7.0 * s);
    if checked {
        p.fill_round(bx, 3.0 * s, pal.accent);
        p.text_raw(
            "\u{E73E}",
            &fonts.icons,
            px_rect(bx.left - 1.0, bx.top - 1.0, bx.right + 1.0, bx.bottom + 1.0),
            luna_ui::palette::on_accent(pal.accent),
        );
    } else {
        p.draw_card(bx, 3.0 * s, pal.card, pal.stroke);
    }
    let fg = if count == Some(0) && !checked {
        pal.text_disabled
    } else {
        pal.text
    };
    p.text_raw(
        &label,
        &fonts.body,
        px_rect(34.0 * s, top, w - 14.0 * s, bot),
        fg,
    );
}

fn paint_scrollbar(p: &mut Painter, w: f32, top: f32, h: f32, n_rows: usize, scroll: f32) {
    let s = p.scale;
    let total = n_rows as f32 * ROW_H_DIP * s;
    if total <= h + 0.5 {
        return;
    }
    let thumb_h = (h * (h / total)).clamp(20.0 * s, h);
    let max_sc = (total - h).max(1.0);
    let ty = top + (h - thumb_h) * (scroll / max_sc).clamp(0.0, 1.0);
    p.fill_round(
        px_rect(
            w - 6.0 * s,
            ty + 2.0 * s,
            w - 3.0 * s,
            ty + thumb_h - 2.0 * s,
        ),
        1.5 * s,
        palette().text_muted,
    );
}

fn paint_footer(
    p: &mut Painter,
    w: f32,
    list_bot: f32,
    hover: Option<FilterHit>,
    spec_empty: bool,
    can_save: bool,
    saved: bool,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    p.fill(
        px_rect(8.0 * s, list_bot + 2.0 * s, w - 8.0 * s, list_bot + 3.0 * s),
        pal.divider,
    );
    let row_h = (FOOTER_H_DIP - 6.0) * 0.5 * s;
    let r0 = list_bot + 6.0 * s;
    let r1 = r0 + row_h;
    let r2 = r1 + row_h;
    if can_save && hover == Some(FilterHit::SaveFolder) {
        p.fill_round(
            px_rect(6.0 * s, r0 + 1.0, w - 6.0 * s, r1 - 1.0),
            5.0 * s,
            pal.hover,
        );
    }
    let save_fg = if !can_save {
        pal.text_disabled
    } else if saved {
        pal.accent
    } else {
        pal.text
    };
    p.text_raw(
        if saved { "\u{E73E}" } else { "\u{E74E}" },
        &fonts.icons,
        px_rect(10.0 * s, r0, 28.0 * s, r1),
        save_fg,
    );
    p.text_raw(
        ts("Save folder filter"),
        &fonts.body,
        px_rect(34.0 * s, r0, w - 10.0 * s, r1),
        save_fg,
    );

    if !spec_empty && hover == Some(FilterHit::ClearFilters) {
        p.fill_round(
            px_rect(6.0 * s, r1 + 1.0, w - 6.0 * s, r2 - 1.0),
            5.0 * s,
            pal.hover,
        );
    }
    let clr_fg = if spec_empty {
        pal.text_disabled
    } else {
        pal.text
    };
    p.text_raw(
        "\u{E74D}",
        &fonts.icons,
        px_rect(10.0 * s, r1, 28.0 * s, r2),
        clr_fg,
    );
    p.text_raw(
        ts("Clear filters"),
        &fonts.body,
        px_rect(34.0 * s, r1, w - 10.0 * s, r2),
        clr_fg,
    );
}
