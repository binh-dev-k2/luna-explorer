//! Tab strip above the toolbar: pure geometry, hit testing and painting.

use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

pub const TABS_DIP: f32 = 38.0;
const START_DIP: f32 = 8.0;
const MIN_TAB_DIP: f32 = 110.0;
const MAX_TAB_DIP: f32 = 230.0;
const PLUS_DIP: f32 = 32.0;
const CLOSE_DIP: f32 = 22.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabHit {
    Tab(usize),
    Close(usize),
    New,
}

pub struct Strip {
    /// `(left, right)` of each tab.
    pub tabs: Vec<(f32, f32)>,
    pub plus: (f32, f32),
}

/// Lays out `n` tabs in `width` pixels: equal widths clamped to a sensible range.
pub fn layout(n: usize, width: f32, s: f32) -> Strip {
    let start = START_DIP * s;
    let avail = (width - start - PLUS_DIP * s - 16.0 * s).max(0.0);
    let w = (avail / n.max(1) as f32).clamp(MIN_TAB_DIP * s, MAX_TAB_DIP * s);
    let tabs: Vec<(f32, f32)> = (0..n)
        .map(|i| (start + i as f32 * w, start + (i + 1) as f32 * w))
        .collect();
    let px = tabs.last().map_or(start, |t| t.1) + 4.0 * s;
    Strip {
        tabs,
        plus: (px, px + PLUS_DIP * s),
    }
}

fn close_rect(tab: (f32, f32), s: f32) -> (f32, f32) {
    (tab.1 - (CLOSE_DIP + 6.0) * s, tab.1 - 6.0 * s)
}

pub fn hit(strip: &Strip, x: f32, s: f32) -> Option<TabHit> {
    if x >= strip.plus.0 && x < strip.plus.1 {
        return Some(TabHit::New);
    }
    let i = strip.tabs.iter().position(|&(a, b)| x >= a && x < b)?;
    let (ca, cb) = close_rect(strip.tabs[i], s);
    Some(if x >= ca && x < cb {
        TabHit::Close(i)
    } else {
        TabHit::Tab(i)
    })
}

pub struct TabsView<'a> {
    pub titles: &'a [String],
    pub home: &'a [bool],
    pub active: usize,
    pub hot: Option<TabHit>,
}

pub fn paint(p: &mut Painter, width: f32, height: f32, v: &TabsView) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    p.fill(px_rect(0.0, 0.0, width, height), pal.surface);
    let strip = layout(v.titles.len(), width, s);
    let (top, bottom) = (6.0 * s, height);
    for (i, &(a, b)) in strip.tabs.iter().enumerate() {
        let active = i == v.active;
        let hovered = matches!(v.hot, Some(TabHit::Tab(j) | TabHit::Close(j)) if j == i);
        let r = px_rect(a + 2.0 * s, top, b - 2.0 * s, bottom + 8.0 * s);
        if active {
            p.fill_round(r, 8.0 * s, pal.base);
        } else if hovered {
            p.fill_round(r, 8.0 * s, pal.hover);
        }
        let glyph = if v.home.get(i).copied().unwrap_or(false) {
            "\u{E80F}"
        } else {
            "\u{E8B7}"
        };
        p.text(
            glyph,
            &fonts.icons,
            px_rect(a + 10.0 * s, top, a + 32.0 * s, bottom),
            pal.accent,
        );
        let color = if active { pal.text } else { pal.text_muted };
        let (ca, cb) = close_rect((a, b), s);
        p.text(
            &v.titles[i],
            &fonts.body,
            px_rect(a + 36.0 * s, top, ca - 4.0 * s, bottom),
            color,
        );
        if active || hovered {
            if v.hot == Some(TabHit::Close(i)) {
                p.fill_round(
                    px_rect(ca, top + 6.0 * s, cb, bottom - 6.0 * s),
                    4.0 * s,
                    pal.card_hover,
                );
            }
            p.text(
                "\u{E711}",
                &fonts.icons,
                px_rect(ca, top, cb, bottom),
                pal.text_muted,
            );
        }
    }
    let (pa, pb) = strip.plus;
    if v.hot == Some(TabHit::New) {
        p.fill_round(
            px_rect(pa, top + 3.0 * s, pb, bottom - 3.0 * s),
            6.0 * s,
            pal.hover,
        );
    }
    p.text(
        "\u{E710}",
        &fonts.icons,
        px_rect(pa, top, pb, bottom),
        pal.text_muted,
    );
}

#[cfg(test)]
mod tests {
    use super::{hit, layout, TabHit};

    #[test]
    fn lays_out_and_hits_tabs_close_and_plus() {
        let strip = layout(3, 1200.0, 1.0);
        assert_eq!(strip.tabs.len(), 3);
        assert!(
            (strip.tabs[0].1 - strip.tabs[0].0 - 230.0).abs() < 0.01,
            "clamped to max width"
        );
        assert!(strip.plus.0 > strip.tabs[2].1);
        assert_eq!(
            hit(&strip, strip.tabs[1].0 + 20.0, 1.0),
            Some(TabHit::Tab(1))
        );
        assert_eq!(
            hit(&strip, strip.tabs[1].1 - 15.0, 1.0),
            Some(TabHit::Close(1))
        );
        assert_eq!(hit(&strip, strip.plus.0 + 5.0, 1.0), Some(TabHit::New));
        assert_eq!(hit(&strip, 1190.0, 1.0), None);
        let narrow = layout(20, 800.0, 1.0);
        assert!(
            (narrow.tabs[0].1 - narrow.tabs[0].0 - 110.0).abs() < 0.01,
            "clamped to min width"
        );
    }
}
