//! Home page painting.

use super::*;

fn draw_icon(p: &mut Painter, icons: &IconCache, c: &Card, x: f32, y: f32, size: f32) {
    let bmp = match &c.kind {
        CardKind::Recent { is_dir } | CardKind::Favorite { is_dir } => {
            let e = FileEntry {
                name: c.label.clone(),
                is_dir: *is_dir,
                size: 0,
                modified: 0,
                created: 0,
                attrs: 0,
            };
            icons.get(p.dc, &e)
        }
        _ => icons.get_for_path(p.dc, &c.path),
    };
    let dest = px_rect(x, y, x + size, y + size);
    if let Some(bmp) = bmp {
        // SAFETY: Bitmap belongs to this context's device; `dest` is a local.
        unsafe {
            p.dc.DrawBitmap(
                &bmp,
                Some(&raw const dest),
                if c.missing { 0.45 } else { 1.0 },
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            )
        };
    } else {
        let pal = palette();
        let (glyph, color) = match &c.kind {
            CardKind::Place(k) => (crate::paint::place_glyph(*k), pal.accent),
            CardKind::Drive(k) => (crate::paint::drive_glyph(*k), pal.accent),
            CardKind::Mtp(k) => (crate::paint::mtp_glyph(*k), pal.accent),
            CardKind::Recent { is_dir } | CardKind::Favorite { is_dir } => {
                let e = FileEntry {
                    name: c.label.clone(),
                    is_dir: *is_dir,
                    size: 0,
                    modified: 0,
                    created: 0,
                    attrs: 0,
                };
                (crate::paint::entry_glyph(&e), crate::paint::icon_color(&e))
            }
        };
        crate::paint::paint_glyph(p, dest, glyph, color);
    }
}

fn paint_card(p: &mut Painter, icons: &IconCache, c: &Card) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let (x0, y0, x1, y1) = c.rect;
    match c.kind {
        CardKind::Place(_) => {
            let icon = 32.0 * s;
            draw_icon(p, icons, c, x0 + 14.0 * s, (y0 + y1 - icon) / 2.0, icon);
            p.text(
                &c.label,
                &fonts.body,
                px_rect(x0 + 56.0 * s, y0, x1 - 10.0 * s, y1),
                pal.text,
            );
        }
        CardKind::Drive(_) | CardKind::Mtp(_) => {
            let icon = 32.0 * s;
            draw_icon(p, icons, c, x0 + 16.0 * s, (y0 + y1 - icon) / 2.0, icon);
            let tx = x0 + 60.0 * s;
            p.text(
                &c.label,
                &fonts.body,
                px_rect(tx, y0 + 8.0 * s, x1 - 16.0 * s, y0 + 32.0 * s),
                pal.text,
            );
            if let Some(used) = c.usage {
                let (bx1, by) = (x1 - 18.0 * s, y0 + 36.0 * s);
                p.fill_round(px_rect(tx, by, bx1, by + 6.0 * s), 3.0 * s, pal.track);
                let color = if used > 0.9 { pal.danger } else { pal.accent };
                p.fill_round(
                    px_rect(tx, by, tx + (bx1 - tx) * used.clamp(0.0, 1.0), by + 6.0 * s),
                    3.0 * s,
                    color,
                );
                p.text(
                    &c.detail,
                    &fonts.header,
                    px_rect(tx, by + 7.0 * s, bx1, y1 - 2.0 * s),
                    pal.text_muted,
                );
            } else if !c.detail.is_empty() {
                p.text_raw(
                    &c.detail,
                    &fonts.header,
                    px_rect(tx, y0 + 34.0 * s, x1 - 16.0 * s, y1 - 2.0 * s),
                    pal.text_muted,
                );
            }
        }
        CardKind::Recent { .. } | CardKind::Favorite { .. } => {
            let icon = 20.0 * s;
            draw_icon(p, icons, c, x0 + 14.0 * s, (y0 + y1 - icon) / 2.0, icon);
            let w = x1 - x0;
            let name_end = x0 + w * 0.42;
            let fg = if c.missing {
                pal.text_disabled
            } else {
                pal.text
            };
            p.text_raw(
                &c.label,
                &fonts.body,
                px_rect(x0 + 46.0 * s, y0, name_end, y1),
                fg,
            );
            p.text_raw(
                &c.detail,
                &fonts.body,
                px_rect(name_end + 12.0 * s, y0, x1 - 130.0 * s, y1),
                pal.text_muted,
            );
            p.text(
                &c.extra,
                &fonts.body_right,
                px_rect(x1 - 125.0 * s, y0, x1 - 16.0 * s, y1),
                pal.text_muted,
            );
        }
    }
}

pub struct Header<'a> {
    pub greeting: &'a str,
}

pub fn paint(
    p: &mut Painter,
    icons: &IconCache,
    cards: &[Card],
    sections: &[Section],
    size: (f32, f32),
    hover: Option<usize>,
    header: &Header,
) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let (w, h) = size;
    let pad = PAD_DIP * s;
    p.fill(px_rect(0.0, 0.0, w, h), pal.base);
    p.text(
        "Home",
        &fonts.display,
        px_rect(pad, pad - 6.0 * s, w - pad, pad + 40.0 * s),
        pal.text,
    );
    p.text(
        header.greeting,
        &fonts.body,
        px_rect(pad, pad + 38.0 * s, w - pad, pad + 62.0 * s),
        pal.text_muted,
    );
    for sec in sections {
        let (x0, y0, x1, y1) = sec.rect;
        p.text(
            sec.title,
            &fonts.title,
            px_rect(x0 + 2.0 * s, sec.title_y, x1, y0 - 6.0 * s),
            pal.text,
        );
        if sec.boxed {
            p.draw_card(px_rect(x0, y0, x1, y1), 8.0 * s, pal.card, pal.stroke);
        }
    }
    for (i, c) in cards.iter().enumerate() {
        let (x0, y0, x1, y1) = c.rect;
        let tile = matches!(c.kind, CardKind::Place(_));
        let r = px_rect(x0, y0, x1, y1);
        let hot = hover == Some(i);
        if tile {
            let bg = if hot { pal.card_hover } else { pal.card };
            p.draw_card(r, 8.0 * s, bg, pal.stroke);
        } else if hot {
            p.fill_round(
                px_rect(x0 + 3.0 * s, y0 + 2.0 * s, x1 - 3.0 * s, y1 - 2.0 * s),
                6.0 * s,
                pal.hover,
            );
        }
        paint_card(p, icons, c);
    }
}
