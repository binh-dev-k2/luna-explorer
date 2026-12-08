//! Painting for the toolbar, column header, rows and empty-state notice.

use crate::layout::{button_x, columns, theme_button_x, Button, BUTTONS};
use luna_core::sort::SortKey;
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

/// One breadcrumb segment already positioned by the scene.
pub struct Crumb {
    pub label: String,
    pub x0: f32,
    pub x1: f32,
}

/// Pointer state of the toolbar: hovered button/crumb and whether the mouse is down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hot {
    pub button: Option<Button>,
    pub super_menu: bool,
    pub crumb: Option<usize>,
    pub pressed: bool,
}

fn hot_fill(p: &Painter, r: luna_render::RectF, pressed: bool) {
    let pal = palette();
    p.fill_round(
        r,
        6.0 * p.scale,
        if pressed { pal.card_hover } else { pal.hover },
    );
}

pub struct ToolbarState<'a> {
    pub hot: Hot,
    pub enabled: [bool; 4],
    pub root_glyph: &'static str,
    pub crumbs: &'a [Crumb],
    pub truncated: bool,
    pub search: SearchBox<'a>,
    /// Typed address being edited (replaces the breadcrumb).
    pub address: Option<&'a crate::textfield::FieldView>,
}

/// Search box content and focus state.
#[derive(Clone, Copy, Debug)]
pub struct SearchBox<'a> {
    pub query: &'a str,
    pub active: bool,
    pub view: &'a crate::textfield::FieldView,
    pub scope: luna_core::search_query::SearchScope,
    pub has_error: bool,
}

pub fn toolbar(p: &mut Painter, width: f32, height: f32, st: &ToolbarState) {
    let s = p.scale;
    p.fill(px_rect(0.0, 0.0, width, height), palette().base);
    p.fill(px_rect(0.0, height - 1.0, width, height), palette().divider);
    let fonts = p.fonts;
    let pad = crate::layout::toolbar_pad_dip(crate::display::opts().density) * s;
    let (top, bottom) = (pad, height - pad);
    for (i, button) in BUTTONS.iter().enumerate() {
        let (a, b) = button_x(i, s);
        if st.hot.button == Some(*button) && st.enabled[i] {
            hot_fill(p, px_rect(a, top, b, bottom), st.hot.pressed);
        }
        let color = if st.enabled[i] {
            palette().text
        } else {
            palette().text_disabled
        };
        p.text(
            button.glyph(),
            &fonts.icons,
            px_rect(a, top, b, bottom),
            color,
        );
    }
    let (ta, tb) = theme_button_x(width, s);
    if st.hot.button == Some(Button::Settings) {
        hot_fill(p, px_rect(ta, top, tb, bottom), st.hot.pressed);
    }
    p.text(
        Button::Settings.glyph(),
        &fonts.icons,
        px_rect(ta, top, tb, bottom),
        palette().text,
    );
    let (ha, hb) = crate::layout::help_button_x(width, s);
    if st.hot.button == Some(Button::Help) {
        hot_fill(p, px_rect(ha, top, hb, bottom), st.hot.pressed);
    }
    p.text(
        Button::Help.glyph(),
        &fonts.icons,
        px_rect(ha, top, hb, bottom),
        palette().text,
    );
    let (bar_left, bar_right) = crate::layout::address_bar_x(width, s);
    if let Some(view) = st.address {
        field(p, px_rect(bar_left, top, bar_right, bottom), view);
        search_box(p, width, top, bottom, &st.search);
        return;
    }
    if bar_right > bar_left {
        let r = px_rect(bar_left, top, bar_right, bottom);
        p.draw_card(r, 6.0 * s, palette().card, palette().stroke);
        let (sma, smb) = crate::layout::super_menu_x(s);
        let sm_rect = px_rect(sma, top + 3.0 * s, smb, bottom - 3.0 * s);
        if st.hot.super_menu {
            hot_fill(p, sm_rect, st.hot.pressed);
        }
        p.text_raw(
            st.root_glyph,
            &fonts.icons,
            sm_rect,
            if st.hot.super_menu {
                palette().accent
            } else {
                palette().text
            },
        );
        let div_x = (smb + 4.0 * s).round();
        p.fill(
            px_rect(div_x, top + 7.0 * s, div_x + 1.0, bottom - 7.0 * s),
            palette().divider,
        );
    }
    if st.truncated {
        if let Some(c) = st.crumbs.first() {
            p.text(
                "\u{2026}",
                &fonts.title,
                px_rect(c.x0 - 22.0 * s, top, c.x0, bottom),
                palette().text_muted,
            );
        }
    }
    let last = st.crumbs.len().saturating_sub(1);
    for (i, c) in st.crumbs.iter().enumerate() {
        if st.hot.crumb == Some(i) {
            hot_fill(
                p,
                px_rect(
                    c.x0 - 6.0 * s,
                    top + 4.0 * s,
                    c.x1 + 6.0 * s,
                    bottom - 4.0 * s,
                ),
                st.hot.pressed,
            );
        }
        let color = if i == last {
            palette().text
        } else {
            palette().text_muted
        };
        p.text(
            &c.label,
            &fonts.title,
            px_rect(c.x0, top, c.x1 + 2.0, bottom),
            color,
        );
        if i < last {
            p.text(
                "\u{203A}",
                &fonts.title,
                px_rect(c.x1 + 4.0 * s, top, c.x1 + 18.0 * s, bottom),
                palette().text_muted,
            );
        }
    }
    search_box(p, width, top, bottom, &st.search);
}

// Action bar, status bar and sort chips live in `paint_bars.rs`.
#[path = "paint_bars.rs"]
mod bars;
pub use crate::paint_rows::{row_band, rows, RowStyle};
pub use bars::{entry_glyph, icon_color, paint_glyph};
pub use bars::{field, FIELD_PAD_DIP};
use bars::{search_box, sort_chips};
pub use bars::{status, StatusBar};

/// Segoe Fluent glyph for a standard shell place.
pub fn place_glyph(kind: luna_core::places::PlaceKind) -> &'static str {
    use luna_core::places::PlaceKind;
    match kind {
        PlaceKind::Desktop => "\u{E7F4}",
        PlaceKind::Downloads => "\u{E896}",
        PlaceKind::Documents => "\u{E8A5}",
        PlaceKind::Pictures => "\u{E91B}",
        PlaceKind::Music => "\u{EC4F}",
        PlaceKind::Videos => "\u{E714}",
    }
}

/// Segoe Fluent glyph for a drive kind.
pub fn drive_glyph(kind: luna_core::places::DriveKind) -> &'static str {
    use luna_core::places::DriveKind;
    match kind {
        DriveKind::Removable => "\u{E88E}",
        DriveKind::Network => "\u{E8CE}",
        DriveKind::Optical => "\u{E958}",
        DriveKind::Fixed | DriveKind::Other => "\u{EDA2}",
    }
}

pub struct Summary {
    /// Grid view: show "Sort by" chips instead of columns.
    pub grid: bool,
    /// Miller columns view: omit column/sort strip.
    pub columns_view: bool,
    /// Recycle Bin view: show Recycle Bin columns instead of filesystem columns.
    pub recycle: bool,
    /// Split view: this pane has focus (accent mark on top).
    pub focused: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn header(
    p: &mut Painter,
    width: f32,
    height: f32,
    sort: SortKey,
    descending: bool,
    summary: &Summary,
    actionbar: &crate::actionbar::ActionBarState,
    hot: Option<SortKey>,
) {
    let s = p.scale;
    let c = columns(width, s);
    let fonts = p.fonts;
    let top = (crate::layout::ACTIONBAR_DIP * s).round();
    crate::actionbar::paint(p, 0.0, top, width, actionbar);
    if summary.focused {
        p.fill(px_rect(0.0, 0.0, width, 2.0 * s), palette().accent);
    }
    p.fill(px_rect(0.0, top, width, height), palette().header_bg);
    p.fill(px_rect(0.0, height - 1.0, width, height), palette().divider);
    if summary.recycle {
        crate::recycle::paint_header(p, top, height, width, sort, descending, hot);
        return;
    }
    if summary.columns_view {
        return;
    }
    let arrow = if descending { " \u{2193}" } else { " \u{2191}" };
    if summary.grid {
        sort_chips(p, top, height, sort, arrow, hot);
        return;
    }
    let cols = std::iter::once(("Name", c.name, Some(SortKey::Name))).chain(
        c.cols
            .iter()
            .map(|&(col, r)| (col.title(), r, col.sort_key())),
    );
    for (title, (x0, x1), key) in cols {
        if key.is_some() && hot == key {
            p.fill_round(
                px_rect(x0 - 10.0 * s, top + 3.0 * s, x1, height - 3.0 * s),
                5.0 * s,
                palette().hover,
            );
        }
        let label = if key == Some(sort) {
            format!("{title}{arrow}")
        } else {
            title.to_owned()
        };
        let color = if key == Some(sort) {
            palette().text
        } else {
            palette().text_muted
        };
        p.text(&label, &fonts.header, px_rect(x0, top, x1, height), color);
    }
}

/// Segoe Fluent icon glyph for an MTP/WPD portable device kind.
pub fn mtp_glyph(kind: luna_core::wpd_path::MtpKind) -> &'static str {
    use luna_core::wpd_path::MtpKind;
    match kind {
        MtpKind::Phone => "\u{E8EA}",
        MtpKind::Camera => "\u{E722}",
        MtpKind::Media => "\u{E8D6}",
    }
}

pub fn notice(p: &mut Painter, x: f32, w: f32, h: f32, text: &str) {
    let fonts = p.fonts;
    p.text(
        text,
        &fonts.title,
        px_rect(x, 0.0, w, h),
        palette().text_muted,
    );
}
