//! Status bar and grid "Sort by" chips.

use super::*;

/// Bottom status bar: item/selection text and view buttons.
/// Everything the status bar shows.
pub struct StatusBar<'a> {
    pub text: &'a str,
    pub view: crate::layout::View,
    pub hot: Option<crate::layout::View>,
    pub preview_open: bool,
    pub preview_hot: bool,
    pub split_open: bool,
    pub split_hot: bool,
}

pub fn status(p: &mut Painter, width: f32, height: f32, bar: &StatusBar) {
    let (text, view, hot) = (bar.text, bar.view, bar.hot);
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    p.fill(px_rect(0.0, 0.0, width, height), pal.surface);
    p.fill(px_rect(0.0, 0.0, width, 1.0), pal.divider);
    p.text(
        text,
        &fonts.header,
        px_rect(16.0 * s, 0.0, width - 120.0 * s, height),
        pal.text_muted,
    );
    for (i, v) in crate::layout::VIEWS.iter().enumerate() {
        let (a, b) = crate::layout::view_button_x(i, width, s);
        let r = px_rect(a, 3.0 * s, b, height - 3.0 * s);
        if *v == view {
            p.fill_round(r, 5.0 * s, pal.selected);
        } else if hot == Some(*v) {
            p.fill_round(r, 5.0 * s, pal.hover);
        }
        let color = if *v == view { pal.text } else { pal.text_muted };
        p.text(v.glyph(), &fonts.icons, r, color);
    }
    let (a, c) = crate::layout::preview_button_x(width, s);
    let r = px_rect(a, 3.0 * s, c, height - 3.0 * s);
    if bar.preview_open {
        p.fill_round(r, 5.0 * s, pal.selected);
    } else if bar.preview_hot {
        p.fill_round(r, 5.0 * s, pal.hover);
    }
    let color = if bar.preview_open {
        pal.text
    } else {
        pal.text_muted
    };
    p.text("\u{E8A1}", &fonts.icons, r, color);
    let (a, c) = crate::layout::split_button_x(width, s);
    let r = px_rect(a, 3.0 * s, c, height - 3.0 * s);
    if bar.split_open {
        p.fill_round(r, 5.0 * s, pal.selected);
    } else if bar.split_hot {
        p.fill_round(r, 5.0 * s, pal.hover);
    }
    // Two side-by-side panels.
    let color = if bar.split_open {
        pal.text
    } else {
        pal.text_muted
    };
    let (cx, cy) = ((a + c) / 2.0, height / 2.0);
    p.fill_round(
        px_rect(cx - 8.0 * s, cy - 6.0 * s, cx - 1.0 * s, cy + 6.0 * s),
        1.5 * s,
        color,
    );
    p.fill_round(
        px_rect(cx + 1.0 * s, cy - 6.0 * s, cx + 8.0 * s, cy + 6.0 * s),
        1.5 * s,
        color,
    );
}

/// Grid header: "Sort by" label followed by one chip per sort key.
pub(super) fn sort_chips(
    p: &mut Painter,
    top: f32,
    height: f32,
    sort: SortKey,
    arrow: &str,
    hot: Option<SortKey>,
) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    p.text(
        "Sort by",
        &fonts.header,
        px_rect(20.0 * s, top, 80.0 * s, height),
        pal.text_muted,
    );
    for (key, label, x0, x1) in crate::layout::sort_chips(s) {
        let r = px_rect(x0, top + 4.0 * s, x1, height - 4.0 * s);
        if key == sort {
            p.fill_round(r, 5.0 * s, pal.selected);
        } else if hot == Some(key) {
            p.fill_round(r, 5.0 * s, pal.hover);
        }
        let text = if key == sort {
            format!("{label}{arrow}")
        } else {
            label.to_owned()
        };
        let color = if key == sort {
            pal.text
        } else {
            pal.text_muted
        };
        p.text(
            &text,
            &fonts.header,
            px_rect(x0 + 10.0 * s, top, x1, height),
            color,
        );
    }
}

pub(super) fn search_box(p: &mut Painter, width: f32, top: f32, bottom: f32, sb: &SearchBox) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let (x0, x1) = crate::layout::search_box_x(width, s);
    let r = px_rect(x0, top, x1, bottom);
    p.fill_round(
        r,
        6.0 * s,
        if sb.active { pal.card_hover } else { pal.card },
    );
    if sb.active {
        // Accent underline marks keyboard focus (Fluent text box style).
        p.fill_round(
            px_rect(x0 + 2.0 * s, bottom - 2.0 * s, x1 - 2.0 * s, bottom),
            1.0 * s,
            pal.accent,
        );
    }
    p.text(
        "\u{E721}",
        &fonts.icons,
        px_rect(x0 + 6.0 * s, top, x0 + 32.0 * s, bottom),
        pal.text_muted,
    );
    let tx = x0 + 36.0 * s;
    if sb.query.is_empty() {
        p.text(
            "Search this folder",
            &fonts.body,
            px_rect(tx, top, x1 - 8.0 * s, bottom),
            pal.text_disabled,
        );
    } else {
        p.text(
            sb.query,
            &fonts.body,
            px_rect(tx, top, x1 - 8.0 * s, bottom),
            pal.text,
        );
    }
    if sb.active {
        let cx = (tx + sb.caret).min(x1 - 8.0 * s);
        p.fill(
            px_rect(cx, top + 8.0 * s, cx + 1.0 * s, bottom - 8.0 * s),
            pal.text,
        );
    }
}
