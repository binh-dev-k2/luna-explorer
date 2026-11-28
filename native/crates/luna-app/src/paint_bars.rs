//! Status bar and grid "Sort by" chips.

use super::*;

/// Bottom status bar: item/selection text and view buttons.
pub fn status(
    p: &mut Painter,
    width: f32,
    height: f32,
    text: &str,
    view: crate::layout::View,
    hot: Option<crate::layout::View>,
) {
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
