//! Status bar and grid "Sort by" chips.

use super::*;
use luna_core::FileEntry;
use luna_render::{rgba, Color};

/// Bottom status bar: item/selection text and view buttons.
/// Everything the status bar shows.
pub struct StatusBar<'a> {
    pub text: &'a str,
    pub view: crate::layout::View,
    pub hot: Option<crate::layout::View>,
    pub preview_open: bool,
    pub preview_hot: bool,
    pub split_open: bool,
    pub split_hot: bool,
    pub group_by: luna_core::group::GroupBy,
    pub group_hot: bool,
    pub thumb_size: u16,
    pub show_slider: bool,
    pub slider_hot: bool,
}

pub fn status(p: &mut Painter, width: f32, height: f32, bar: &StatusBar) {
    let (text, view, hot) = (bar.text, bar.view, bar.hot);
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    p.fill(px_rect(0.0, 0.0, width, height), pal.surface);
    p.fill(px_rect(0.0, 0.0, width, 1.0), pal.divider);
    let text_right = if bar.show_slider {
        crate::layout::thumb_slider_x(width, s).0 - 10.0 * s
    } else {
        crate::layout::group_button_x(width, s).0 - 10.0 * s
    };
    if text_right > 24.0 * s {
        p.text(
            text,
            &fonts.header,
            px_rect(16.0 * s, 0.0, text_right, height),
            pal.text_muted,
        );
    }
    if bar.show_slider {
        let (sa, sb) = crate::layout::thumb_slider_x(width, s);
        let t = (f32::from(bar.thumb_size.saturating_sub(crate::grid::MIN_THUMB_DIP))
            / f32::from(crate::grid::MAX_THUMB_DIP - crate::grid::MIN_THUMB_DIP))
        .clamp(0.0, 1.0);
        let cy = height / 2.0;
        let kx = sa + (sb - sa) * t;
        p.fill_round(
            px_rect(sa, cy - 1.5 * s, sb, cy + 1.5 * s),
            1.5 * s,
            pal.track,
        );
        p.fill_round(
            px_rect(sa, cy - 1.5 * s, kx.max(sa + 2.0), cy + 1.5 * s),
            1.5 * s,
            pal.accent,
        );
        let kr = 5.0 * s;
        p.fill_round(
            px_rect(kx - kr, cy - kr, kx + kr, cy + kr),
            kr,
            if bar.slider_hot { pal.accent } else { pal.text },
        );
    }
    let (ga, gb) = crate::layout::group_button_x(width, s);
    let gr = px_rect(ga, 4.0 * s, gb, height - 4.0 * s);
    if bar.group_by != luna_core::group::GroupBy::None {
        p.fill_round(gr, 5.0 * s, pal.selected);
    } else if bar.group_hot {
        p.fill_round(gr, 5.0 * s, pal.hover);
    }
    let glabel = format!(
        "{}: {}",
        crate::i18n::ts("Group"),
        crate::i18n::ts(bar.group_by.label())
    );
    p.text_raw(
        &glabel,
        &fonts.header,
        px_rect(ga + 8.0 * s, 0.0, gb - 6.0 * s, height),
        if bar.group_by != luna_core::group::GroupBy::None {
            pal.text
        } else {
            pal.text_muted
        },
    );
    for (i, v) in crate::layout::VIEWS.iter().enumerate() {
        let (a, b) = crate::layout::view_button_x(i, width, s);
        let r = px_rect(a, 4.0 * s, b, height - 4.0 * s);
        if *v == view {
            p.draw_card(r, 5.0 * s, pal.card_hover, pal.stroke);
        } else if hot == Some(*v) {
            p.fill_round(r, 5.0 * s, pal.hover);
        }
        let color = if *v == view { pal.text } else { pal.text_muted };
        if *v == crate::layout::View::Columns {
            let (cx, cy) = ((a + b) / 2.0, height / 2.0);
            for dx in [-6.0, -1.0, 4.0] {
                p.fill_round(
                    px_rect(cx + dx * s, cy - 5.0 * s, cx + (dx + 3.0) * s, cy + 5.0 * s),
                    1.0 * s,
                    color,
                );
            }
        } else {
            p.text(v.glyph(), &fonts.icons, r, color);
        }
    }
    let (a, c) = crate::layout::preview_button_x(width, s);
    let r = px_rect(a, 3.0 * s, c, height - 3.0 * s);
    if bar.preview_open {
        p.fill_round(r, 5.0 * s, pal.selected);
    } else if bar.preview_hot {
        p.fill_round(r, 5.0 * s, pal.hover);
    }
    let color = if bar.preview_open {
        pal.text
    } else {
        pal.text_muted
    };
    p.text("\u{E8A1}", &fonts.icons, r, color);
    let (a, c) = crate::layout::split_button_x(width, s);
    let r = px_rect(a, 3.0 * s, c, height - 3.0 * s);
    if bar.split_open {
        p.fill_round(r, 5.0 * s, pal.selected);
    } else if bar.split_hot {
        p.fill_round(r, 5.0 * s, pal.hover);
    }
    // Two side-by-side panels.
    let color = if bar.split_open {
        pal.text
    } else {
        pal.text_muted
    };
    let (cx, cy) = ((a + c) / 2.0, height / 2.0);
    p.fill_round(
        px_rect(cx - 8.0 * s, cy - 6.0 * s, cx - 1.0 * s, cy + 6.0 * s),
        1.5 * s,
        color,
    );
    p.fill_round(
        px_rect(cx + 1.0 * s, cy - 6.0 * s, cx + 8.0 * s, cy + 6.0 * s),
        1.5 * s,
        color,
    );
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

pub(super) fn search_box(p: &mut Painter, width: f32, top: f32, bottom: f32, sb: &SearchBox) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let (x0, x1) = crate::layout::search_box_x(width, s);
    let (sc0, sc1) = crate::layout::search_scope_x(width, s);
    let r = px_rect(x0, top, x1, bottom);
    let bg = if sb.active { pal.card_hover } else { pal.card };
    let border = if sb.has_error { pal.danger } else { pal.stroke };
    p.draw_card(r, 6.0 * s, bg, border);
    if sb.active {
        // Accent underline marks keyboard focus (Fluent text box style).
        p.fill_round(
            px_rect(x0 + 2.0 * s, bottom - 2.0 * s, x1 - 2.0 * s, bottom),
            1.0 * s,
            if sb.has_error { pal.danger } else { pal.accent },
        );
    }
    p.text(
        "\u{E721}",
        &fonts.icons,
        px_rect(x0 + 6.0 * s, top, x0 + 32.0 * s, bottom),
        if sb.active {
            pal.accent
        } else {
            pal.text_muted
        },
    );
    let tx = x0 + 36.0 * s;
    let text_right = sc0 - 6.0 * s;
    if sb.query.is_empty() {
        p.text(
            sb.scope.label(),
            &fonts.body,
            px_rect(tx, top, text_right, bottom),
            pal.text_muted,
        );
        if sb.active {
            p.fill(
                px_rect(tx, top + 8.0 * s, tx + 1.0 * s, bottom - 8.0 * s),
                pal.text,
            );
        }
    } else {
        p.push_clip(px_rect(tx - 1.0 * s, top, text_right + 1.0 * s, bottom));
        let draw_x = tx - sb.view.shift;
        if sb.active {
            if let Some((a, b)) = sb.view.sel {
                let band = Color {
                    a: 0.45,
                    ..pal.accent
                };
                p.fill(
                    px_rect(draw_x + a, top + 6.0 * s, draw_x + b, bottom - 6.0 * s),
                    band,
                );
            }
        }
        p.text_raw(
            sb.query,
            &fonts.body,
            px_rect(draw_x, top, draw_x + 100_000.0, bottom),
            pal.text,
        );
        if sb.active {
            let cx = draw_x + sb.view.caret_x;
            p.fill(
                px_rect(cx, top + 8.0 * s, cx + 1.0 * s, bottom - 8.0 * s),
                pal.text,
            );
        }
        p.pop_clip();
    }
    p.fill(
        px_rect(sc0, top + 6.0 * s, sc0 + 1.0, bottom - 6.0 * s),
        pal.divider,
    );
    let sc_glyph = match sb.scope {
        luna_core::search_query::SearchScope::CurrentFolder => "\u{E70D}",
        luna_core::search_query::SearchScope::Subfolders => "\u{E8F4}",
        luna_core::search_query::SearchScope::Everywhere => "\u{E774}",
    };
    p.text(
        sc_glyph,
        &fonts.icons,
        px_rect(sc0 + 2.0 * s, top, sc1 - 2.0 * s, bottom),
        pal.text_muted,
    );
}

/// Placeholder icon color by kind until shell icons arrive (M1b).
pub fn icon_color(e: &FileEntry) -> Color {
    if e.is_dir {
        return rgba(236, 192, 88, 0.95);
    }
    match e.ext().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" => rgba(94, 186, 125, 0.95),
        "mp4" | "mkv" | "mov" | "avi" | "webm" => rgba(110, 160, 240, 0.95),
        "mp3" | "wav" | "flac" | "m4a" => rgba(230, 120, 190, 0.95),
        "pdf" => rgba(225, 92, 92, 0.95),
        "zip" | "rar" | "7z" | "tar" | "gz" => rgba(176, 132, 220, 0.95),
        "exe" | "msi" | "bat" | "cmd" | "ps1" => rgba(120, 210, 220, 0.95),
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" => rgba(90, 140, 230, 0.95),
        _ => rgba(150, 160, 190, 0.85),
    }
}

/// Segoe Fluent glyph for a folder or file type until its real shell icon finishes decoding.
pub fn entry_glyph(e: &FileEntry) -> &'static str {
    if e.is_dir {
        return "\u{E8B7}";
    }
    match e.ext().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "heic" | "avif" => "\u{EB9F}",
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v" => "\u{E714}",
        "mp3" | "wav" | "flac" | "m4a" | "ogg" => "\u{E8D6}",
        "zip" | "rar" | "7z" | "tar" | "gz" => "\u{F012}",
        "exe" | "msi" | "bat" | "cmd" | "ps1" => "\u{E756}",
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "json" | "toml" | "yaml" | "yml" | "md" => {
            "\u{E943}"
        }
        _ => "\u{E8A5}",
    }
}

/// Draws a Segoe Fluent icon glyph scaled smoothly to fit `dest`.
pub fn paint_glyph(p: &mut Painter, dest: luna_render::RectF, glyph: &str, color: Color) {
    crate::bench_first_glyph();
    let fonts = p.fonts;
    let box_h = dest.bottom - dest.top;
    let ratio = (box_h / (16.0 * p.scale).max(1.0)).clamp(0.75, 4.0);
    if (ratio - 1.0).abs() < 0.05 {
        p.text_raw(glyph, &fonts.icons, dest, color);
        return;
    }
    let cx = (dest.left + dest.right) * 0.5;
    let cy = (dest.top + dest.bottom) * 0.5;
    let saved = luna_render::push_scale_center(p.dc, cx, cy, ratio, 0.0, 0.0);
    p.text_raw(glyph, &fonts.icons, dest, color);
    luna_render::restore_transform(p.dc, saved);
}

/// Horizontal padding inside a text field.
pub const FIELD_PAD_DIP: f32 = 6.0;

/// A focused single-line text field (Fluent text box): solid fill, hairline border, accent
/// underline, selection band and caret. The caret does not blink, so idle stays at 0% CPU.
pub fn field(p: &mut Painter, r: luna_render::RectF, view: &crate::textfield::FieldView) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    p.fill_round(r, 4.0 * s, pal.overlay_bg);
    let h = 0.5 * s;
    p.stroke_round(
        px_rect(r.left + h, r.top + h, r.right - h, r.bottom - h),
        4.0 * s,
        pal.divider,
        1.0 * s,
    );
    p.fill_round(
        px_rect(
            r.left + 1.0 * s,
            r.bottom - 2.0 * s,
            r.right - 1.0 * s,
            r.bottom,
        ),
        1.0 * s,
        pal.accent,
    );
    let pad = FIELD_PAD_DIP * s;
    p.push_clip(px_rect(
        r.left + pad - 1.0 * s,
        r.top,
        r.right - pad + 1.0 * s,
        r.bottom,
    ));
    let x = r.left + pad - view.shift;
    let (y0, y1) = (r.top + 4.0 * s, r.bottom - 4.0 * s);
    if let Some((a, b)) = view.sel {
        // Text selection needs more contrast than a selected row.
        let band = Color {
            a: 0.45,
            ..pal.accent
        };
        p.fill(px_rect(x + a, y0, x + b, y1), band);
    }
    // A very wide box so the format never trims the text being edited.
    p.text_raw(
        &view.text,
        &fonts.body,
        px_rect(x, r.top, x + 100_000.0, r.bottom),
        pal.text,
    );
    let cx = x + view.caret_x;
    p.fill(
        px_rect(cx, y0 + 1.0 * s, cx + 1.0 * s, y1 - 1.0 * s),
        pal.text,
    );
    p.pop_clip();
}
