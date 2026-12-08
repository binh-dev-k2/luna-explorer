//! Tab strip in the custom title bar: pure geometry, hit testing and painting.

use luna_render::{px_rect, rgba};
use luna_ui::theme::palette;
use luna_ui::Painter;

pub const TABS_DIP: f32 = 38.0;
pub const CAPTION_BTN_DIP: f32 = 46.0;
pub const CAPTION_GROUP_DIP: f32 = CAPTION_BTN_DIP * 3.0;
const START_DIP: f32 = 8.0;
const SIDEBAR_BTN_DIP: f32 = 30.0;
const MIN_TAB_DIP: f32 = 110.0;
const MAX_TAB_DIP: f32 = 230.0;
const PLUS_DIP: f32 = 32.0;
const CLOSE_DIP: f32 = 22.0;
/// Empty caption space kept between the `+` button and Min/Max/Close for dragging.
const DRAG_RESERVE_DIP: f32 = 48.0;

const SCROLL_BTN_DIP: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionButton {
    Min,
    Max,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabHit {
    SidebarToggle,
    Tab(usize),
    Close(usize),
    New,
    ScrollLeft,
    ScrollRight,
}

pub struct Strip {
    pub sidebar_toggle: (f32, f32),
    /// `(left, right)` of each tab (shifted by scroll offset; clipped to `view_x0..view_x1`).
    pub tabs: Vec<(f32, f32)>,
    pub plus: (f32, f32),
    pub scroll_left: Option<(f32, f32)>,
    pub scroll_right: Option<(f32, f32)>,
    pub view_x0: f32,
    pub view_x1: f32,
    pub max_scroll: f32,
    pub scroll_x: f32,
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

/// Lays out `n` tabs in `width` pixels with optional horizontal scrolling when tabs overflow.
pub fn layout(n: usize, width: f32, s: f32) -> Strip {
    layout_scrolled(n, width, s, 0.0)
}

pub fn layout_scrolled(n: usize, width: f32, s: f32, scroll_x: f32) -> Strip {
    let sb_x0 = START_DIP * s;
    let sb_x1 = sb_x0 + SIDEBAR_BTN_DIP * s;
    let start = sb_x1 + 4.0 * s;
    let reserved = (CAPTION_GROUP_DIP + DRAG_RESERVE_DIP) * s;
    let avail = (width - start - PLUS_DIP * s - reserved).max(0.0);
    let min_cap_x = (width - CAPTION_GROUP_DIP * s).max(start);
    let fit = avail / n.max(1) as f32;
    let overflowing = fit < MIN_TAB_DIP * s && n > 1;
    let sb = SCROLL_BTN_DIP * s;
    let (view_x0, tab_w, view_avail) = if overflowing {
        let va = (avail - sb * 2.0 - 4.0 * s).max(MIN_TAB_DIP * s);
        (start + sb, MIN_TAB_DIP * s, va)
    } else {
        (start, fit.min(MAX_TAB_DIP * s).max(44.0 * s), avail)
    };
    let total_w = n as f32 * tab_w;
    let max_scroll = (total_w - view_avail).max(0.0);
    let clamped_scroll = if overflowing {
        scroll_x.clamp(0.0, max_scroll)
    } else {
        0.0
    };
    let view_x1 = (view_x0 + total_w.min(view_avail))
        .min(min_cap_x - PLUS_DIP * s - if overflowing { sb + 8.0 * s } else { 4.0 * s });
    let tabs: Vec<(f32, f32)> = (0..n)
        .map(|i| {
            let a = view_x0 + i as f32 * tab_w - clamped_scroll;
            (a, a + tab_w)
        })
        .collect();
    let scroll_left = overflowing.then_some((start, start + sb));
    let scroll_right = overflowing.then_some((view_x1 + 2.0 * s, view_x1 + 2.0 * s + sb));
    let px = if overflowing {
        view_x1 + 4.0 * s + sb
    } else {
        tabs.last().map_or(start, |t| t.1) + 4.0 * s
    };
    let pb = (px + PLUS_DIP * s).min(min_cap_x);
    Strip {
        sidebar_toggle: (sb_x0, sb_x1),
        tabs,
        plus: (px.min(pb), pb),
        scroll_left,
        scroll_right,
        view_x0,
        view_x1,
        max_scroll,
        scroll_x: clamped_scroll,
    }
}

/// Adjusts `scroll_x` so tab `active` stays completely inside the visible tab strip.
pub fn ensure_tab_visible(n: usize, active: usize, width: f32, s: f32, scroll_x: f32) -> f32 {
    let strip = layout_scrolled(n, width, s, scroll_x);
    let Some(&(a, b)) = strip.tabs.get(active) else {
        return strip.scroll_x;
    };
    let mut next = strip.scroll_x;
    if a < strip.view_x0 {
        next -= strip.view_x0 - a;
    } else if b > strip.view_x1 {
        next += b - strip.view_x1;
    }
    next.clamp(0.0, strip.max_scroll)
}

fn close_rect(tab: (f32, f32), s: f32) -> (f32, f32) {
    (tab.1 - (CLOSE_DIP + 6.0) * s, tab.1 - 6.0 * s)
}

pub fn hit(strip: &Strip, x: f32, s: f32) -> Option<TabHit> {
    if x >= strip.sidebar_toggle.0 && x < strip.sidebar_toggle.1 {
        return Some(TabHit::SidebarToggle);
    }
    if let Some((a, b)) = strip.scroll_left {
        if x >= a && x < b {
            return Some(TabHit::ScrollLeft);
        }
    }
    if let Some((a, b)) = strip.scroll_right {
        if x >= a && x < b {
            return Some(TabHit::ScrollRight);
        }
    }
    if x >= strip.plus.0 && x < strip.plus.1 {
        return Some(TabHit::New);
    }
    if x < strip.view_x0 || x >= strip.view_x1 {
        return None;
    }
    let i = strip
        .tabs
        .iter()
        .position(|&(a, b)| x >= a.max(strip.view_x0) && x < b.min(strip.view_x1))?;
    let (ca, cb) = close_rect(strip.tabs[i], s);
    let (ca, cb) = (ca.max(strip.view_x0), cb.min(strip.view_x1));
    Some(if cb > ca && x >= ca && x < cb {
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
    pub scroll_x: f32,
    pub caption_hot: Option<CaptionButton>,
    pub caption_pressed: Option<CaptionButton>,
    pub maximized: bool,
    pub window_active: bool,
    pub sidebar_collapsed: bool,
}

pub fn paint(p: &mut Painter, width: f32, height: f32, v: &TabsView) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let fx = luna_ui::palette::effects();
    p.fill(px_rect(0.0, 0.0, width, height), pal.surface);
    let strip = layout_scrolled(v.titles.len(), width, s, v.scroll_x);
    let (top, bottom) = (6.0 * s, height);
    let (sa, sb) = strip.sidebar_toggle;
    if v.hot == Some(TabHit::SidebarToggle) {
        p.fill_round(
            px_rect(sa, top + 3.0 * s, sb, bottom - 3.0 * s),
            6.0 * s,
            pal.hover,
        );
    }
    let sb_glyph = if v.sidebar_collapsed {
        "\u{E8A0}"
    } else {
        "\u{E89F}"
    };
    let sb_fg = if v.hot == Some(TabHit::SidebarToggle) {
        pal.text
    } else if v.window_active {
        pal.text_muted
    } else {
        pal.text_disabled
    };
    p.text(sb_glyph, &fonts.icons, px_rect(sa, top, sb, bottom), sb_fg);
    p.push_clip(px_rect(strip.view_x0, 0.0, strip.view_x1, height));
    for (i, &(a, b)) in strip.tabs.iter().enumerate() {
        if b <= strip.view_x0 || a >= strip.view_x1 {
            continue;
        }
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
            "\u{F12B}"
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
    p.pop_clip();
    for (btn, glyph, hit_kind) in [
        (strip.scroll_left, "\u{E76B}", TabHit::ScrollLeft),
        (strip.scroll_right, "\u{E76C}", TabHit::ScrollRight),
    ] {
        if let Some((sa, sb)) = btn {
            if v.hot == Some(hit_kind) {
                p.fill_round(
                    px_rect(sa, top + 3.0 * s, sb, bottom - 3.0 * s),
                    5.0 * s,
                    pal.hover,
                );
            }
            p.text(
                glyph,
                &fonts.icons,
                px_rect(sa, top, sb, bottom),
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
#[path = "tabstrip_tests.rs"]
mod tests;
