//! Settings card (gear button / Ctrl+,): segmented choices laid out as pure geometry, so hit
//! testing and painting share one layout.

use crate::display::Display;
use crate::i18n::Lang;
use crate::layout::View;
use luna_render::{px_rect, rgba};
use luna_ui::palette::Mode;
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Theme(Mode),
    View(View),
    Hidden(bool),
    Extensions(bool),
    Thumbnails(bool),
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

struct Row {
    label: &'static str,
    hint: &'static str,
    options: &'static [(Choice, &'static str)],
}

const ROWS: [Row; 11] = [
    Row {
        label: "Language",
        hint: "Menus, labels and messages",
        options: &[
            (Choice::Language(Lang::English), "English"),
            (Choice::Language(Lang::Vietnamese), "Tiếng Việt"),
        ],
    },
    Row {
        label: "Theme",
        hint: "System follows the Windows setting",
        options: &[
            (Choice::Theme(Mode::System), "System"),
            (Choice::Theme(Mode::Light), "Light"),
            (Choice::Theme(Mode::Dark), "Dark"),
        ],
    },
    Row {
        label: "Default view",
        hint: "Used for new tabs and windows",
        options: &[
            (Choice::View(View::Details), "Details"),
            (Choice::View(View::Grid), "Grid"),
            (Choice::View(View::Columns), "Columns"),
        ],
    },
    Row {
        label: "Hidden files",
        hint: "Also Ctrl+H",
        options: &[
            (Choice::Hidden(false), "Hide"),
            (Choice::Hidden(true), "Show"),
        ],
    },
    Row {
        label: "File extensions",
        hint: "Show .txt, .jpg… after names",
        options: &[
            (Choice::Extensions(true), "Show"),
            (Choice::Extensions(false), "Hide"),
        ],
    },
    Row {
        label: "Thumbnails",
        hint: "Photo and video previews in grid view",
        options: &[
            (Choice::Thumbnails(true), "On"),
            (Choice::Thumbnails(false), "Off"),
        ],
    },
    Row {
        label: "Default file manager",
        hint: "Open folders and Win+E in Luna",
        options: &[
            (Choice::DefaultFm(false), "Off"),
            (Choice::DefaultFm(true), "On"),
            (Choice::RestoreExplorer, "Restore"),
        ],
    },
    Row {
        label: "Search index",
        hint: "NTFS index (hides folders you cannot open)",
        options: &[
            (Choice::SearchIndex(false), "Off"),
            (Choice::SearchIndex(true), "On"),
        ],
    },
    Row {
        label: "Start with Windows",
        hint: "Keep Win+Alt+E launcher hotkey active",
        options: &[
            (Choice::Autostart(false), "Off"),
            (Choice::Autostart(true), "On"),
        ],
    },
    Row {
        label: "Installation",
        hint: "Start menu, uninstall from Windows Settings",
        options: &[(Choice::Install, "Install"), (Choice::Updates, "Updates")],
    },
    Row {
        label: "Columns",
        hint: "Right-click the column header to pick columns",
        options: &[(Choice::ResetColumns, "Reset")],
    },
];

/// `(left, top, right, bottom)` in pixels.
type Rect = (f32, f32, f32, f32);

const CARD_W_DIP: f32 = 600.0;
const CARD_H_DIP: f32 = 668.0;
const ROW_H_DIP: f32 = 50.0;
const CHIP_W_DIP: f32 = 78.0;

pub fn card_rect(w: f32, h: f32, s: f32) -> (f32, f32, f32, f32) {
    let cw = (w - 48.0 * s).min(CARD_W_DIP * s);
    let ch = (h - 48.0 * s).min(CARD_H_DIP * s);
    let (x, y) = ((w - cw) / 2.0, (h - ch) / 2.0);
    (x, y, x + cw, y + ch)
}

/// Whether `c` is the current value.
fn selected(c: Choice, d: &Display) -> bool {
    match c {
        Choice::Theme(m) => d.theme == m,
        Choice::View(v) => d.view == v,
        Choice::Hidden(b) => d.hidden == b,
        Choice::Extensions(b) => d.extensions == b,
        Choice::Thumbnails(b) => d.thumbnails == b,
        Choice::Language(l) => d.lang == l,
        Choice::SearchIndex(b) => d.search_index == b,
        Choice::Autostart(b) => d.autostart == b,
        Choice::DefaultFm(b) => d.default_fm == b,
        Choice::RestoreExplorer => false,
        Choice::Install => d.installed,
        Choice::Updates => false,
        Choice::ResetColumns | Choice::Close => false,
    }
}

/// Every clickable chip: `(choice, label, rect)`.
fn chips(w: f32, h: f32, s: f32) -> Vec<(Choice, &'static str, Rect)> {
    let (x0, y0, x1, _) = card_rect(w, h, s);
    let pad = 28.0 * s;
    let mut out = vec![(
        Choice::Close,
        "\u{E711}",
        (x1 - 48.0 * s, y0 + 14.0 * s, x1 - 14.0 * s, y0 + 48.0 * s),
    )];
    for (r, row) in ROWS.iter().enumerate() {
        let top = y0 + 72.0 * s + r as f32 * ROW_H_DIP * s;
        let (cy0, cy1) = (top + 9.0 * s, top + 41.0 * s);
        let n = row.options.len() as f32;
        let mut x = x1 - pad - n * CHIP_W_DIP * s;
        for &(choice, label) in row.options {
            out.push((choice, label, (x, cy0, x + CHIP_W_DIP * s - 4.0 * s, cy1)));
            x += CHIP_W_DIP * s;
        }
        let _ = x0;
    }
    out
}

/// Chip under the pointer; `Some(Close)` also for clicks outside the card.
pub fn hit(w: f32, h: f32, s: f32, x: f32, y: f32) -> Option<Choice> {
    let (x0, y0, x1, y1) = card_rect(w, h, s);
    if x < x0 || x >= x1 || y < y0 || y >= y1 {
        return Some(Choice::Close);
    }
    chips(w, h, s)
        .into_iter()
        .find(|(_, _, (a, b, c, d))| x >= *a && x < *c && y >= *b && y < *d)
        .map(|(choice, _, _)| choice)
}

pub fn paint(p: &mut Painter, w: f32, h: f32, d: &Display, hot: Option<Choice>) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    p.fill(px_rect(0.0, 0.0, w, h), rgba(0, 0, 0, 0.45));
    let (x0, y0, x1, y1) = card_rect(w, h, s);
    p.fill_round(px_rect(x0, y0, x1, y1), 12.0 * s, pal.overlay_bg);
    let pad = 28.0 * s;
    p.text(
        "Settings",
        &fonts.display,
        px_rect(x0 + pad, y0 + 18.0 * s, x1 - pad, y0 + 64.0 * s),
        pal.text,
    );
    for (r, row) in ROWS.iter().enumerate() {
        let top = y0 + 72.0 * s + r as f32 * ROW_H_DIP * s;
        if r > 0 {
            p.fill(px_rect(x0 + pad, top, x1 - pad, top + 1.0), pal.divider);
        }
        // Text stops before the widest row of chips.
        let text_right = x1 - pad - 3.0 * CHIP_W_DIP * s - 8.0 * s;
        p.text(
            row.label,
            &fonts.body,
            px_rect(x0 + pad, top + 4.0 * s, text_right, top + 25.0 * s),
            pal.text,
        );
        p.text(
            row.hint,
            &fonts.body,
            px_rect(x0 + pad, top + 24.0 * s, text_right, top + 46.0 * s),
            pal.text_muted,
        );
    }
    for (choice, label, (a, b, c, e)) in chips(w, h, s) {
        let r = px_rect(a, b, c, e);
        let on = selected(choice, d);
        if choice == Choice::Close {
            if hot == Some(choice) {
                p.fill_round(r, 6.0 * s, pal.hover);
            }
            p.text(label, &fonts.icons, r, pal.text_muted);
            continue;
        }
        let bg = if on {
            pal.accent
        } else if hot == Some(choice) {
            pal.card_hover
        } else {
            pal.hover
        };
        p.fill_round(r, 6.0 * s, bg);
        let color = if on {
            rgba(255, 255, 255, 1.0)
        } else {
            pal.text
        };
        p.text(label, &fonts.header_center, r, color);
    }
    p.text(
        "Saved automatically",
        &fonts.caption,
        px_rect(x0 + pad, y1 - 34.0 * s, x1 - pad, y1 - 10.0 * s),
        pal.text_muted,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_hit_and_outside_closes() {
        let (w, h) = (1200.0, 800.0);
        assert_eq!(hit(w, h, 1.0, 5.0, 5.0), Some(Choice::Close));
        for (choice, _, (a, b, c, d)) in chips(w, h, 1.0) {
            assert_eq!(hit(w, h, 1.0, (a + c) / 2.0, (b + d) / 2.0), Some(choice));
        }
        let (x0, y0, _, _) = card_rect(w, h, 1.0);
        assert_eq!(hit(w, h, 1.0, x0 + 40.0, y0 + 100.0), None, "row label");
        let last = chips(w, h, 1.0).last().unwrap().2;
        assert!(
            last.3 < card_rect(w, h, 1.0).3 - 30.0,
            "fits above the footer"
        );
    }

    #[test]
    fn selection_reflects_display() {
        let d = Display::default();
        assert!(selected(Choice::Theme(Mode::System), &d));
        assert!(selected(Choice::Hidden(false), &d));
        assert!(!selected(Choice::Extensions(false), &d));
    }
}
