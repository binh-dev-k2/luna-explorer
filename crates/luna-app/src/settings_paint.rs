//! Painting for the Fluent 2 two-pane categorized Settings modal with opaque layering,
//! crisp subtitles, scrollable content cards, spring toggles, and gliding segmented pills.

use super::settings_paint_controls::paint_row;
use super::{build_layout, Choice, SettingsContext, SettingsTab};
use crate::display::Display;
use luna_render::{push_scale_center, px_rect, restore_transform, rgba};
use luna_ui::motion::{ease_out_back, ease_out_quint, Ripple};
use luna_ui::theme::palette;
use luna_ui::Painter;

/// Live animation snapshot passed to [`paint_animated`].
#[derive(Clone, Debug)]
pub struct SettingsAnim<'a> {
    pub open_t: f32,
    pub nav_y: Option<f32>,
    pub tab_slide_dy: f32,
    pub toggle_t: [f32; 8],
    pub seg_theme: Option<f32>,
    pub seg_lang: Option<f32>,
    pub seg_density: Option<f32>,
    pub seg_view: Option<f32>,
    pub ripples: &'a [Ripple],
}

impl Default for SettingsAnim<'static> {
    fn default() -> Self {
        Self {
            open_t: 1.0,
            nav_y: None,
            tab_slide_dy: 0.0,
            toggle_t: [0.0; 8],
            seg_theme: None,
            seg_lang: None,
            seg_density: None,
            seg_view: None,
            ripples: &[],
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_animated(
    p: &mut Painter,
    w: f32,
    h: f32,
    tab: SettingsTab,
    d: &Display,
    ctx: &SettingsContext,
    hot: Option<Choice>,
    anim: &SettingsAnim,
) {
    paint_inner(p, w, h, tab, d, ctx, hot, Some(anim));
}

#[allow(clippy::too_many_arguments)]
fn paint_inner(
    p: &mut Painter,
    w: f32,
    h: f32,
    tab: SettingsTab,
    d: &Display,
    ctx: &SettingsContext,
    hot: Option<Choice>,
    anim: Option<&SettingsAnim>,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let open_t = anim.map_or(1.0, |a| a.open_t.clamp(0.0, 1.0));
    let scrim_a = 0.56 * ease_out_quint(open_t);
    p.fill(px_rect(0.0, 0.0, w, h), rgba(0, 0, 0, scrim_a));
    let l = build_layout(w, h, s, tab, d, ctx);
    let (x0, y0, x1, y1) = l.card;
    let card = px_rect(x0, y0, x1, y1);
    let mut saved = None;
    if open_t < 0.999 {
        let ease = ease_out_back(open_t);
        let scale = 0.92 + 0.08 * ease;
        let dy = 12.0 * s * (1.0 - ease);
        saved = Some(push_scale_center(
            p.dc,
            (x0 + x1) * 0.5,
            (y0 + y1) * 0.5,
            scale,
            0.0,
            dy,
        ));
    }

    p.draw_shadow(card, 12.0 * s);
    p.draw_card(card, 12.0 * s, pal.overlay_bg, pal.stroke_strong);
    p.fill_round(
        px_rect(x0 + 1.0, y0 + 1.0, l.rail_x1, y1 - 1.0),
        11.0 * s,
        pal.overlay_rail,
    );
    p.fill(
        px_rect(l.rail_x1 - 12.0 * s, y0 + 1.0, l.rail_x1, y1 - 1.0),
        pal.overlay_rail,
    );
    p.fill(
        px_rect(l.rail_x1, y0 + 1.0, l.rail_x1 + 1.0, y1 - 1.0),
        pal.divider,
    );
    p.text(
        "Settings",
        &fonts.display,
        px_rect(
            x0 + 20.0 * s,
            y0 + 16.0 * s,
            l.rail_x1 - 12.0 * s,
            y0 + 58.0 * s,
        ),
        pal.text,
    );

    let mut active_cy = 0.0_f32;
    let mut nav_x0 = x0;
    for (t, (nx0, ny0, nx1, ny1)) in &l.nav {
        let nr = px_rect(*nx0, *ny0, *nx1, *ny1);
        let active = *t == tab;
        let hovered = hot == Some(Choice::Tab(*t));
        if active || hovered {
            p.fill_round(nr, 6.0 * s, if active { pal.hover } else { pal.card });
        }
        if active {
            active_cy = (ny0 + ny1) * 0.5;
            nav_x0 = *nx0;
        }
        p.text_raw(
            t.glyph(),
            &fonts.icons,
            px_rect(nx0 + 10.0 * s, *ny0, nx0 + 34.0 * s, *ny1),
            if active { pal.accent } else { pal.text_muted },
        );
        p.text(
            t.label(),
            &fonts.body,
            px_rect(nx0 + 38.0 * s, *ny0, nx1 - 8.0 * s, *ny1),
            if active { pal.text } else { pal.text_muted },
        );
    }
    let ind_cy = anim.and_then(|a| a.nav_y).unwrap_or(active_cy);
    p.fill_round(
        px_rect(
            nav_x0 + 2.0 * s,
            ind_cy - 8.0 * s,
            nav_x0 + 5.0 * s,
            ind_cy + 8.0 * s,
        ),
        1.5 * s,
        pal.accent,
    );

    p.text(
        "Saved automatically",
        &fonts.caption_left,
        px_rect(
            x0 + 20.0 * s,
            y1 - 32.0 * s,
            l.rail_x1 - 12.0 * s,
            y1 - 10.0 * s,
        ),
        pal.text_muted,
    );
    p.text(
        tab.label(),
        &fonts.title,
        px_rect(l.header.0, l.header.1, l.header.2, l.header.3),
        pal.text,
    );
    let cr = px_rect(l.close.0, l.close.1, l.close.2, l.close.3);
    if hot == Some(Choice::Close) {
        p.fill_round(cr, 6.0 * s, pal.hover);
    }
    p.text_raw("\u{E711}", &fonts.icons, cr, pal.text_muted);

    let slide_dy = anim.map_or(0.0, |a| a.tab_slide_dy);
    p.push_clip(px_rect(
        l.rail_x1 + 2.0,
        l.view_top,
        x1 - 4.0,
        l.view_bottom,
    ));
    for sec in &l.cards {
        p.text(
            sec.title,
            &fonts.header,
            px_rect(
                sec.title_rect.0,
                sec.title_rect.1 + slide_dy,
                sec.title_rect.2,
                sec.title_rect.3 + slide_dy,
            ),
            pal.text_muted,
        );
        let box_r = px_rect(
            sec.rect.0,
            sec.rect.1 + slide_dy,
            sec.rect.2,
            sec.rect.3 + slide_dy,
        );
        p.draw_card(box_r, 8.0 * s, pal.card, pal.stroke);
        for (ri, row) in sec.rows.iter().enumerate() {
            paint_row(p, row, ri > 0, slide_dy, d, hot, anim);
        }
    }
    if l.max_scroll > 0.5 {
        let vh = (l.view_bottom - l.view_top).max(1.0);
        let th = ((vh / l.content_h) * vh).clamp(28.0 * s, vh * 0.9);
        let ty = l.view_top + (l.scroll / l.max_scroll) * (vh - th);
        p.fill_round(
            px_rect(x1 - 9.0 * s, ty, x1 - 4.0 * s, ty + th),
            2.5 * s,
            pal.stroke_strong,
        );
    }
    p.pop_clip();

    if let Some(a) = anim {
        p.push_clip(card);
        for rip in a.ripples.iter().filter(|r| r.target == 1) {
            p.draw_ripple(rip.x, rip.y, rip.radius(), rip.alpha());
        }
        p.pop_clip();
    }
    if let Some(s) = saved {
        restore_transform(p.dc, s);
    }
}
