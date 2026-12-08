//! Command bar below the toolbar: Cut, Copy, Paste, Rename, Delete, Share, Tag.
//! Collapses to icon-only buttons when the pane is narrow and shows keyboard tooltips on hover.

use crate::i18n::ts;
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Cut,
    Copy,
    Paste,
    Rename,
    Delete,
    Share,
    Tag,
}

pub const ACTIONS: [Action; 7] = [
    Action::Cut,
    Action::Copy,
    Action::Paste,
    Action::Rename,
    Action::Delete,
    Action::Share,
    Action::Tag,
];

impl Action {
    pub fn idx(self) -> usize {
        ACTIONS.iter().position(|&a| a == self).unwrap_or(0)
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Cut => "\u{E8C6}",
            Self::Copy => "\u{E8C8}",
            Self::Paste => "\u{E77F}",
            Self::Rename => "\u{E8AC}",
            Self::Delete => "\u{E74D}",
            Self::Share => "\u{E72D}",
            Self::Tag => "\u{E8EC}",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Cut => "Cut",
            Self::Copy => "Copy",
            Self::Paste => "Paste",
            Self::Rename => "Rename",
            Self::Delete => "Delete",
            Self::Share => "Share",
            Self::Tag => "Tag",
        }
    }

    fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::Cut => Some("Ctrl+X"),
            Self::Copy => Some("Ctrl+C"),
            Self::Paste => Some("Ctrl+V"),
            Self::Rename => Some("F2"),
            Self::Delete => Some("Del"),
            Self::Share | Self::Tag => None,
        }
    }
}

pub struct ActionBarState {
    pub enabled: [bool; 7],
    pub hot: Option<Action>,
    pub visible: bool,
    pub show_filter: bool,
    pub filter_count: usize,
    pub filter_open: bool,
    pub filter_hot: bool,
}

const FILTER_W_DIP: f32 = 100.0;

/// `(left, right)` of the Filter pill button at the right side of the action bar.
pub fn filter_rect(width: f32, s: f32) -> Option<(f32, f32)> {
    let min_x = layout(width, s)[ACTIONS.len() - 1].2 + 10.0 * s;
    let right = width - 14.0 * s;
    let left = right - FILTER_W_DIP * s;
    (left >= min_x).then_some((left, right))
}

pub fn filter_hit(x: f32, width: f32, s: f32) -> bool {
    filter_rect(width, s).is_some_and(|(a, b)| x >= a && x < b)
}

pub fn layout(_width: f32, s: f32) -> [(Action, f32, f32); 7] {
    let mut x = 14.0 * s;
    let gap = 4.0 * s;
    let w = 34.0 * s;
    ACTIONS.map(|a| {
        let slot = (a, x, x + w);
        x += w + gap;
        slot
    })
}

pub fn hit_at(x: f32, width: f32, s: f32) -> Option<Action> {
    layout(width, s)
        .into_iter()
        .find(|&(_, a, b)| x >= a && x < b)
        .map(|(act, _, _)| act)
}

pub fn tooltip_text(a: Action) -> String {
    let label = ts(a.label());
    match a.shortcut() {
        Some(k) => format!("{label} ({k})"),
        None => label.to_owned(),
    }
}

pub fn paint(p: &mut Painter, top: f32, bottom: f32, width: f32, st: &ActionBarState) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    p.fill(px_rect(0.0, top, width, bottom), pal.base);
    p.fill(px_rect(0.0, bottom - 1.0, width, bottom), pal.divider);
    if !st.visible {
        return;
    }
    let slots = layout(width, s);
    let mut last_x = 0.0f32;
    for (act, x0, x1) in slots {
        last_x = x1;
        if x0 >= width - 8.0 * s {
            break;
        }
        let enabled = st.enabled[act.idx()];
        let r = px_rect(x0, top + 3.0 * s, x1.min(width - 6.0 * s), bottom - 4.0 * s);
        if enabled && st.hot == Some(act) {
            p.fill_round(r, 5.0 * s, pal.hover);
        }
        let fg = if enabled { pal.text } else { pal.text_disabled };
        p.text(act.glyph(), &fonts.icons, r, fg);
    }
    let right_limit = if st.show_filter {
        if let Some((fx0, fx1)) = filter_rect(width, s) {
            paint_filter_pill(p, fx0, top, fx1, bottom, st);
            fx0 - 8.0 * s
        } else {
            width - 12.0 * s
        }
    } else {
        width - 12.0 * s
    };
    if let Some(hot) = st.hot {
        let tip_x0 = (last_x + 12.0 * s).max(right_limit - 160.0 * s);
        if tip_x0 + 70.0 * s < right_limit {
            let tip = tooltip_text(hot);
            let r = px_rect(tip_x0, top + 4.0 * s, right_limit, bottom - 5.0 * s);
            p.fill_round(r, 4.0 * s, pal.card);
            p.text_raw(
                &tip,
                &fonts.header,
                px_rect(r.left + 8.0 * s, r.top, r.right - 6.0 * s, r.bottom),
                pal.text_muted,
            );
        }
    }
}

fn paint_filter_pill(
    p: &mut Painter,
    x0: f32,
    top: f32,
    x1: f32,
    bottom: f32,
    st: &ActionBarState,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let r = px_rect(x0, top + 3.0 * s, x1, bottom - 4.0 * s);
    let active = st.filter_count > 0 || st.filter_open;
    let fg = if active {
        p.fill_round(r, 6.0 * s, pal.accent);
        luna_ui::palette::on_accent(pal.accent)
    } else {
        if st.filter_hot {
            p.fill_round(r, 6.0 * s, pal.hover);
        } else {
            p.draw_card(r, 6.0 * s, pal.card, pal.stroke);
        }
        pal.text
    };
    p.text_raw(
        "\u{E71C}",
        &fonts.icons,
        px_rect(x0 + 7.0 * s, r.top, x0 + 23.0 * s, r.bottom),
        fg,
    );
    let base = crate::i18n::ts("Filter");
    let label = if st.filter_count > 0 {
        format!("{base} ({})", st.filter_count)
    } else {
        base.to_owned()
    };
    p.text_raw(
        &label,
        &fonts.header,
        px_rect(x0 + 24.0 * s, r.top, x1 - 18.0 * s, r.bottom),
        fg,
    );
    let chev = if st.filter_open {
        "\u{E70E}"
    } else {
        "\u{E70D}"
    };
    p.text_raw(
        chev,
        &fonts.icons,
        px_rect(x1 - 18.0 * s, r.top, x1 - 5.0 * s, r.bottom),
        fg,
    );
}

#[cfg(test)]
mod tests {
    use super::{hit_at, layout, tooltip_text, Action};
    use crate::i18n::{set_lang, Lang};

    #[test]
    fn actionbar_lays_out_icon_only_buttons_and_hits() {
        let wide = layout(900.0, 1.0);
        assert!(wide.windows(2).all(|w| w[0].2 < w[1].1));
        assert_eq!(wide[6].2 - wide[6].1, 34.0);
        assert_eq!(hit_at(wide[0].1 + 5.0, 900.0, 1.0), Some(Action::Cut));
        assert_eq!(hit_at(wide[6].1 + 5.0, 900.0, 1.0), Some(Action::Tag));
        let narrow = layout(520.0, 1.0);
        assert!(narrow[6].2 < 320.0);
        set_lang(Lang::Vietnamese);
        assert_eq!(tooltip_text(Action::Cut), "Cắt (Ctrl+X)");
        assert_eq!(tooltip_text(Action::Tag), "Gắn nhãn");
    }
}
