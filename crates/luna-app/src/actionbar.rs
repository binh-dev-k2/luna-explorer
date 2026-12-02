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

    fn wide_dip(self) -> f32 {
        match self {
            Self::Cut => 62.0,
            Self::Copy => 82.0,
            Self::Paste => 60.0,
            Self::Rename => 82.0,
            Self::Delete => 62.0,
            Self::Share => 78.0,
            Self::Tag => 82.0,
        }
    }
}

pub struct ActionBarState {
    pub enabled: [bool; 7],
    pub hot: Option<Action>,
    pub visible: bool,
}

pub fn compact(width: f32, s: f32) -> bool {
    width < 680.0 * s
}

pub fn layout(width: f32, s: f32) -> [(Action, f32, f32); 7] {
    let icon_only = compact(width, s);
    let mut x = 14.0 * s;
    let gap = 4.0 * s;
    ACTIONS.map(|a| {
        let w = if icon_only {
            34.0 * s
        } else {
            a.wide_dip() * s
        };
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
    let icon_only = compact(width, s);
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
        if icon_only {
            p.text(act.glyph(), &fonts.icons, r, fg);
        } else {
            p.text(
                act.glyph(),
                &fonts.icons,
                px_rect(x0 + 4.0 * s, r.top, x0 + 24.0 * s, r.bottom),
                fg,
            );
            p.text(
                act.label(),
                &fonts.header,
                px_rect(x0 + 24.0 * s, r.top, x1 - 4.0 * s, r.bottom),
                fg,
            );
        }
    }
    if let Some(hot) = st.hot {
        let tip_x0 = (last_x + 12.0 * s).max(width - 170.0 * s);
        if tip_x0 + 70.0 * s < width {
            let tip = tooltip_text(hot);
            let r = px_rect(tip_x0, top + 4.0 * s, width - 12.0 * s, bottom - 5.0 * s);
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

#[cfg(test)]
mod tests {
    use super::{compact, hit_at, layout, tooltip_text, Action};
    use crate::i18n::{set_lang, Lang};

    #[test]
    fn actionbar_hides_labels_when_narrow_and_hits_buttons() {
        assert!(!compact(900.0, 1.0));
        assert!(compact(520.0, 1.0));
        let wide = layout(900.0, 1.0);
        assert!(wide.windows(2).all(|w| w[0].2 < w[1].1));
        assert_eq!(hit_at(wide[0].1 + 5.0, 900.0, 1.0), Some(Action::Cut));
        assert_eq!(hit_at(wide[6].1 + 5.0, 900.0, 1.0), Some(Action::Tag));
        let narrow = layout(520.0, 1.0);
        assert!(narrow[6].2 < 320.0);
        set_lang(Lang::Vietnamese);
        assert_eq!(tooltip_text(Action::Cut), "Cắt (Ctrl+X)");
        assert_eq!(tooltip_text(Action::Tag), "Gắn nhãn");
    }
}
