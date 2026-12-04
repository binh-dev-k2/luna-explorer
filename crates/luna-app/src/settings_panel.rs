//! Fluent 2 two-pane categorized Settings model, layout geometry, and hit-testing.

use crate::display::{Density, Display};
use crate::i18n::Lang;
use crate::layout::View;
use luna_ui::palette::Mode;

#[path = "settings_paint.rs"]
mod settings_paint;
#[path = "settings_specs.rs"]
mod settings_specs;

pub use settings_paint::{paint_animated, SettingsAnim};
use settings_specs::specs;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Files,
    System,
    App,
}

pub const TABS: [SettingsTab; 4] = [
    SettingsTab::Appearance,
    SettingsTab::Files,
    SettingsTab::System,
    SettingsTab::App,
];

impl SettingsTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Files => "Files & View",
            Self::System => "Search & System",
            Self::App => "About & Updates",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Appearance => "\u{E790}",
            Self::Files => "\u{E8B7}",
            Self::System => "\u{E713}",
            Self::App => "\u{E946}",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Tab(SettingsTab),
    Theme(Mode),
    Density(Density),
    VisualEffects(bool),
    SmoothAnimations(bool),
    View(View),
    Hidden(bool),
    Extensions(bool),
    Thumbnails(bool),
    ConfirmRecycle(bool),
    Language(Lang),
    SearchIndex(bool),
    Autostart(bool),
    DefaultFm(bool),
    RestoreExplorer,
    Install,
    Updates,
    ResetColumns,
    Close,
}

pub type Rect = (f32, f32, f32, f32);

pub enum ControlKind {
    Toggle { on: bool, choice: Choice },
    Segmented(&'static [(Choice, &'static str)]),
    Button { choice: Choice, label: &'static str },
}

pub struct RowView {
    pub label: &'static str,
    pub hint: &'static str,
    pub rect: Rect,
    pub control: ControlKind,
}

pub struct CardView {
    pub title: &'static str,
    pub title_rect: Rect,
    pub rect: Rect,
    pub rows: Vec<RowView>,
}

pub struct HitTarget {
    pub choice: Choice,
    pub rect: Rect,
}

pub struct PanelLayout {
    pub card: Rect,
    pub rail_x1: f32,
    pub nav: Vec<(SettingsTab, Rect)>,
    pub close: Rect,
    pub header: Rect,
    pub cards: Vec<CardView>,
    pub hits: Vec<HitTarget>,
}

pub(super) const CARD_W_DIP: f32 = 800.0;
pub(super) const CARD_H_DIP: f32 = 540.0;
pub(super) const RAIL_W_DIP: f32 = 204.0;
const NAV_H_DIP: f32 = 38.0;
const ROW_H_DIP: f32 = 54.0;
const SEG_W_DIP: f32 = 72.0;
const BTN_W_DIP: f32 = 88.0;

pub fn card_rect(w: f32, h: f32, s: f32) -> Rect {
    let cw = (w - 40.0 * s).min(CARD_W_DIP * s);
    let ch = (h - 32.0 * s).min(CARD_H_DIP * s);
    let (x, y) = ((w - cw) * 0.5, (h - ch) * 0.5);
    (x, y, x + cw, y + ch)
}

pub fn selected(c: Choice, d: &Display) -> bool {
    match c {
        Choice::Theme(m) => d.theme == m,
        Choice::Density(den) => d.density == den,
        Choice::VisualEffects(b) => d.visual_effects == b,
        Choice::SmoothAnimations(b) => d.smooth_animations == b,
        Choice::View(v) => d.view == v,
        Choice::Hidden(b) => d.hidden == b,
        Choice::Extensions(b) => d.extensions == b,
        Choice::Thumbnails(b) => d.thumbnails == b,
        Choice::ConfirmRecycle(b) => d.confirm_recycle == b,
        Choice::Language(l) => d.lang == l,
        Choice::SearchIndex(b) => d.search_index == b,
        Choice::Autostart(b) => d.autostart == b,
        Choice::DefaultFm(b) => d.default_fm == b,
        Choice::Install => d.installed,
        _ => false,
    }
}

pub fn build_layout(w: f32, h: f32, s: f32, tab: SettingsTab, d: &Display) -> PanelLayout {
    let card @ (x0, y0, x1, _) = card_rect(w, h, s);
    let rail_x1 = x0 + RAIL_W_DIP * s;
    let close = (x1 - 44.0 * s, y0 + 12.0 * s, x1 - 12.0 * s, y0 + 44.0 * s);
    let mut hits = vec![HitTarget {
        choice: Choice::Close,
        rect: close,
    }];

    let mut nav = Vec::with_capacity(TABS.len());
    for (i, &t) in TABS.iter().enumerate() {
        let ny = y0 + 74.0 * s + i as f32 * (NAV_H_DIP + 4.0) * s;
        let nr = (x0 + 10.0 * s, ny, rail_x1 - 10.0 * s, ny + NAV_H_DIP * s);
        nav.push((t, nr));
        hits.push(HitTarget {
            choice: Choice::Tab(t),
            rect: nr,
        });
    }

    let cx0 = rail_x1 + 24.0 * s;
    let cx1 = x1 - 24.0 * s;
    let header = (cx0, y0 + 18.0 * s, close.0 - 8.0 * s, y0 + 52.0 * s);
    let mut y = y0 + 62.0 * s;
    let mut cards = Vec::new();
    for spec in specs(tab, d) {
        let title_rect = (cx0 + 2.0 * s, y, cx1, y + 24.0 * s);
        y += 28.0 * s;
        let box_top = y;
        let mut rows = Vec::with_capacity(spec.rows.len());
        for row in spec.rows {
            let rr = (cx0, y, cx1, y + ROW_H_DIP * s);
            let rx = cx1 - 16.0 * s;
            match row.control {
                ControlKind::Toggle { choice, .. } => {
                    hits.push(HitTarget {
                        choice,
                        rect: (
                            rx - 90.0 * s,
                            y + 10.0 * s,
                            rx,
                            y + ROW_H_DIP * s - 10.0 * s,
                        ),
                    });
                }
                ControlKind::Segmented(opts) => {
                    let sw = SEG_W_DIP * s;
                    let mut sx = rx - opts.len() as f32 * sw;
                    for &(choice, _) in opts {
                        let sr = (sx, y + 9.0 * s, sx + sw, y + ROW_H_DIP * s - 9.0 * s);
                        hits.push(HitTarget { choice, rect: sr });
                        sx += sw;
                    }
                }
                ControlKind::Button { choice, .. } => {
                    let br = (
                        rx - BTN_W_DIP * s,
                        y + 12.0 * s,
                        rx,
                        y + ROW_H_DIP * s - 12.0 * s,
                    );
                    hits.push(HitTarget { choice, rect: br });
                }
            }
            rows.push(RowView {
                label: row.label,
                hint: row.hint,
                rect: rr,
                control: row.control,
            });
            y += ROW_H_DIP * s;
        }
        cards.push(CardView {
            title: spec.title,
            title_rect,
            rect: (cx0, box_top, cx1, y),
            rows,
        });
        y += 14.0 * s;
    }

    PanelLayout {
        card,
        rail_x1,
        nav,
        close,
        header,
        cards,
        hits,
    }
}

pub fn hit(
    w: f32,
    h: f32,
    s: f32,
    tab: SettingsTab,
    d: &Display,
    x: f32,
    y: f32,
) -> Option<Choice> {
    let layout = build_layout(w, h, s, tab, d);
    let (x0, y0, x1, y1) = layout.card;
    if x < x0 || x >= x1 || y < y0 || y >= y1 {
        return Some(Choice::Close);
    }
    layout
        .hits
        .into_iter()
        .find(|t| x >= t.rect.0 && x < t.rect.2 && y >= t.rect.1 && y < t.rect.3)
        .map(|t| t.choice)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_and_controls_hit_without_overflow() {
        let d = Display::default();
        let (w, h) = (1280.0, 820.0);
        assert_eq!(
            hit(w, h, 1.0, SettingsTab::Appearance, &d, 5.0, 5.0),
            Some(Choice::Close)
        );
        for tab in TABS {
            let l = build_layout(w, h, 1.0, tab, &d);
            for t in &l.hits {
                let mx = (t.rect.0 + t.rect.2) * 0.5;
                let my = (t.rect.1 + t.rect.3) * 0.5;
                assert_eq!(hit(w, h, 1.0, tab, &d, mx, my), Some(t.choice));
                assert!(
                    t.rect.3 <= l.card.3 - 10.0,
                    "control fits inside card for {tab:?}"
                );
            }
        }
    }

    #[test]
    fn selection_reflects_display() {
        let d = Display::default();
        assert!(selected(Choice::Theme(Mode::System), &d));
        assert!(selected(Choice::Density(Density::Normal), &d));
        assert!(selected(Choice::ConfirmRecycle(false), &d));
        assert!(selected(Choice::VisualEffects(true), &d));
        assert!(selected(Choice::SmoothAnimations(true), &d));
    }
}
