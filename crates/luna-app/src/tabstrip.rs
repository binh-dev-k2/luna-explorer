//! Tab strip in the custom title bar: pure geometry, hit testing and painting.

use luna_render::{px_rect, rgba};
use luna_ui::theme::palette;
use luna_ui::Painter;

pub const TABS_DIP: f32 = 38.0;
pub const CAPTION_BTN_DIP: f32 = 46.0;
pub const CAPTION_GROUP_DIP: f32 = CAPTION_BTN_DIP * 3.0;
const START_DIP: f32 = 8.0;
const MIN_TAB_DIP: f32 = 110.0;
const MAX_TAB_DIP: f32 = 230.0;
const PLUS_DIP: f32 = 32.0;
const CLOSE_DIP: f32 = 22.0;
/// Empty caption space kept between the `+` button and Min/Max/Close for dragging.
const DRAG_RESERVE_DIP: f32 = 48.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionButton {
    Min,
    Max,
    Close,
}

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

/// `(button, left, right)` bounds in physical pixels for Min, Max/Restore, and Close.
pub fn caption_rects(width: f32, s: f32) -> [(CaptionButton, f32, f32); 3] {
    let bw = CAPTION_BTN_DIP * s;
    let close_a = (width - bw).max(0.0);
    let max_a = (close_a - bw).max(0.0);
    let min_a = (max_a - bw).max(0.0);
    [
        (CaptionButton::Min, min_a, max_a),
        (CaptionButton::Max, max_a, close_a),
        (CaptionButton::Close, close_a, width),
    ]
}

/// Hit-tests the right-aligned window caption buttons (`Min`, `Max`, `Close`).
pub fn caption_hit(width: f32, x: f32, s: f32) -> Option<CaptionButton> {
    caption_rects(width, s)
        .into_iter()
        .find(|&(_, a, b)| x >= a && x < b)
        .map(|(btn, _, _)| btn)
}

/// Lays out `n` tabs in `width` pixels, reserving room for caption buttons and drag area.
pub fn layout(n: usize, width: f32, s: f32) -> Strip {
    let start = START_DIP * s;
    let reserved = (CAPTION_GROUP_DIP + DRAG_RESERVE_DIP) * s;
    let avail = (width - start - PLUS_DIP * s - reserved).max(0.0);
    let fit = avail / n.max(1) as f32;
    let w = if fit < MIN_TAB_DIP * s {
        fit.max(44.0 * s)
    } else {
        fit.min(MAX_TAB_DIP * s)
    };
    let min_cap_x = (width - CAPTION_GROUP_DIP * s).max(start);
    let plus_limit = (min_cap_x - PLUS_DIP * s - 4.0 * s).max(start);
    let tabs: Vec<(f32, f32)> = (0..n)
        .filter_map(|i| {
            let a = start + i as f32 * w;
            let b = (a + w).min(plus_limit);
            (b > a + 24.0 * s).then_some((a, b))
        })
        .collect();
    let px = tabs.last().map_or(start, |t| t.1) + 4.0 * s;
    let pb = (px + PLUS_DIP * s).min(min_cap_x);
    Strip {
        tabs,
        plus: (px.min(pb), pb),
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
    pub caption_hot: Option<CaptionButton>,
    pub caption_pressed: Option<CaptionButton>,
    pub maximized: bool,
    pub window_active: bool,
}

pub fn paint(p: &mut Painter, width: f32, height: f32, v: &TabsView) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let fx = luna_ui::palette::effects();
    p.fill(px_rect(0.0, 0.0, width, height), pal.surface);
    let strip = layout(v.titles.len(), width, s);
    let (top, bottom) = (6.0 * s, height);
    for (i, &(a, b)) in strip.tabs.iter().enumerate() {
        let active = i == v.active;
        let hovered = matches!(v.hot, Some(TabHit::Tab(j) | TabHit::Close(j)) if j == i);
        let r = px_rect(a + 2.0 * s, top, b - 2.0 * s, bottom + 8.0 * s);
        if active {
            p.fill_round(r, 8.0 * s, pal.base);
            if fx {
                p.stroke_round(
                    px_rect(
                        r.left + 0.5 * s,
                        r.top + 0.5 * s,
                        r.right - 0.5 * s,
                        r.bottom,
                    ),
                    8.0 * s,
                    pal.stroke,
                    1.0 * s,
                );
            }
        } else if hovered {
            p.fill_round(
                px_rect(r.left, r.top + 2.0 * s, r.right, bottom - 4.0 * s),
                6.0 * s,
                pal.hover,
            );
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
        let color = if active {
            pal.text
        } else if v.window_active {
            pal.text_muted
        } else {
            pal.text_disabled
        };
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
        if v.window_active {
            pal.text_muted
        } else {
            pal.text_disabled
        },
    );
    paint_caption_buttons(p, width, height, s, v);
}

fn paint_caption_buttons(p: &mut Painter, width: f32, height: f32, s: f32, v: &TabsView) {
    let pal = palette();
    let fonts = p.fonts;
    for (btn, ca, cb) in caption_rects(width, s) {
        let hot = v.caption_hot == Some(btn);
        let pressed = v.caption_pressed == Some(btn);
        let r = px_rect(ca, 0.0, cb, height);
        match (btn, pressed, hot) {
            (CaptionButton::Close, true, _) => p.fill(r, rgba(176, 37, 24, 1.0)),
            (CaptionButton::Close, false, true) => p.fill(r, rgba(196, 43, 28, 1.0)),
            (_, true, _) => p.fill(r, pal.card_hover),
            (_, false, true) => p.fill(r, pal.hover),
            _ => {}
        }
        let fg = if btn == CaptionButton::Close && (hot || pressed) {
            rgba(255, 255, 255, 1.0)
        } else if v.window_active {
            pal.text
        } else {
            pal.text_disabled
        };
        let glyph = match btn {
            CaptionButton::Min => "\u{E921}",
            CaptionButton::Max if v.maximized => "\u{E923}",
            CaptionButton::Max => "\u{E922}",
            CaptionButton::Close => "\u{E8BB}",
        };
        p.text(glyph, &fonts.icons, r, fg);
    }
}

#[cfg(test)]
mod tests {
    use super::{caption_hit, caption_rects, hit, layout, CaptionButton, TabHit};

    #[test]
    fn lays_out_and_hits_tabs_close_plus_and_caption() {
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
        assert_eq!(hit(&strip, 1000.0, 1.0), None);
        assert_eq!(caption_hit(1200.0, 1000.0, 1.0), None);
        assert_eq!(caption_hit(1200.0, 1070.0, 1.0), Some(CaptionButton::Min));
        assert_eq!(caption_hit(1200.0, 1120.0, 1.0), Some(CaptionButton::Max));
        assert_eq!(caption_hit(1200.0, 1180.0, 1.0), Some(CaptionButton::Close));

        let narrow = layout(20, 800.0, 1.0);
        let min_cap_x = caption_rects(800.0, 1.0)[0].1;
        assert!(
            narrow.plus.1 <= min_cap_x + 0.01,
            "tabs and + never overlap caption buttons"
        );
    }
}
