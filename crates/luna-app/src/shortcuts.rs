//! Keyboard shortcut reference (F1): the single list of shortcuts and its overlay painting.

use luna_render::{px_rect, rgba};
use luna_ui::theme::palette;
use luna_ui::Painter;

pub type Group = (&'static str, &'static [(&'static str, &'static str)]);

/// Every shortcut Luna supports, grouped for the help overlay.
pub const GROUPS: [Group; 6] = [
    (
        "Navigation",
        &[
            ("Alt+\u{2190}", "Back"),
            ("Alt+\u{2192}", "Forward"),
            ("Alt+\u{2191} / Backspace", "Up one level"),
            ("Enter", "Open selected item"),
            ("F5 / Ctrl+R", "Refresh"),
            ("F2", "Rename"),
            ("Mouse back / forward", "Back / Forward"),
            ("Ctrl+`", "Open in Terminal"),
            ("Ctrl+K / Win+Alt+E", "Quick launcher"),
        ],
    ),
    (
        "Selection",
        &[
            ("Arrow keys", "Move selection"),
            ("Shift+Arrows", "Extend selection"),
            ("Home / End", "First / last item"),
            ("Ctrl+A", "Select all"),
            ("Ctrl+Click", "Toggle item"),
            ("Shift+Click", "Select range"),
            ("Type a name", "Jump to item"),
        ],
    ),
    (
        "Files",
        &[
            ("Ctrl+C / Ctrl+X", "Copy / Cut"),
            ("Ctrl+V", "Paste"),
            ("Ctrl+Z / Ctrl+Y", "Undo / Redo"),
            ("Delete", "Move to Recycle Bin"),
            ("Shift+Delete", "Delete permanently"),
            ("Ctrl+Shift+N", "New folder"),
            ("Ctrl+Shift+C", "Copy path"),
            ("Shift+F10 / Menu", "Context menu"),
            ("Alt+Enter", "Properties"),
        ],
    ),
    (
        "Tabs",
        &[
            ("Ctrl+T", "New tab"),
            ("Ctrl+W", "Close tab"),
            ("Ctrl+Shift+T", "Reopen closed tab"),
            ("Ctrl+Tab", "Next tab"),
            ("Ctrl+Shift+Tab", "Previous tab"),
            ("Ctrl+1\u{2026}9", "Go to tab"),
            ("Middle-click folder", "Open in new tab"),
        ],
    ),
    (
        "Split view",
        &[
            ("Ctrl+\\", "Split view"),
            ("F6 / Tab", "Switch pane"),
            ("F5", "Copy to other pane"),
            ("Shift+F5", "Move to other pane"),
        ],
    ),
    (
        "View & search",
        &[
            ("Ctrl+F / Ctrl+E", "Search this folder"),
            ("Ctrl+L / Alt+D / F4", "Type a path"),
            ("Tab (address bar)", "Complete folder name"),
            ("Enter (search box)", "Search subfolders"),
            ("Esc", "Clear search / close"),
            ("Space", "Quick Preview"),
            ("Alt+P", "Preview pane"),
            ("Ctrl+B", "Toggle sidebar"),
            ("Ctrl+Shift+6", "Details view"),
            ("Ctrl+Shift+2", "Grid view"),
            ("Ctrl+H", "Show hidden files"),
            ("Ctrl+N / drag tab out", "New window"),
            ("Ctrl+,", "Settings"),
            ("F1", "Keyboard shortcuts"),
        ],
    ),
];

/// Which groups go in each of the three columns.
const COLUMNS: [&[usize]; 3] = [&[0, 1], &[2, 3], &[5, 4]];
const ROW_DIP: f32 = 26.0;

/// Card rectangle centered in a `w` x `h` window.
pub fn card_rect(w: f32, h: f32, s: f32) -> (f32, f32, f32, f32) {
    let cw = (w - 64.0 * s).min(1000.0 * s);
    let ch = (h - 64.0 * s).min(640.0 * s);
    let x = (w - cw) / 2.0;
    let y = (h - ch) / 2.0;
    (x, y, x + cw, y + ch)
}

pub fn paint(p: &mut Painter, w: f32, h: f32) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    p.fill(px_rect(0.0, 0.0, w, h), rgba(0, 0, 0, 0.50));
    let (x0, y0, x1, y1) = card_rect(w, h, s);
    let card = px_rect(x0, y0, x1, y1);
    p.draw_shadow(card, 12.0 * s);
    let border = if luna_ui::palette::effects() {
        pal.stroke
    } else {
        pal.divider
    };
    p.draw_card(card, 12.0 * s, pal.overlay_bg, border);
    let pad = 28.0 * s;
    p.text(
        "Keyboard shortcuts",
        &fonts.display,
        px_rect(x0 + pad, y0 + 18.0 * s, x1 - pad, y0 + 64.0 * s),
        pal.text,
    );
    p.text(
        "Press Esc or F1 to close",
        &fonts.body_right,
        px_rect(x0 + pad, y0 + 26.0 * s, x1 - pad, y0 + 56.0 * s),
        pal.text_muted,
    );
    let col_w = (x1 - x0 - 2.0 * pad) / COLUMNS.len() as f32;
    for (c, groups) in COLUMNS.iter().enumerate() {
        let cx = x0 + pad + c as f32 * col_w;
        let mut y = y0 + 84.0 * s;
        for &g in *groups {
            let (title, rows) = GROUPS[g];
            p.text(
                title,
                &fonts.header,
                px_rect(cx, y, cx + col_w, y + 24.0 * s),
                pal.accent,
            );
            y += 28.0 * s;
            for (keys, what) in rows {
                if y + ROW_DIP * s > y1 - 12.0 * s {
                    break;
                }
                let key_w = col_w * 0.48;
                p.fill_round(
                    px_rect(
                        cx,
                        y + 2.0 * s,
                        cx + key_w - 8.0 * s,
                        y + ROW_DIP * s - 4.0 * s,
                    ),
                    5.0 * s,
                    pal.card_hover,
                );
                p.text(
                    keys,
                    &fonts.header,
                    px_rect(
                        cx + 8.0 * s,
                        y,
                        cx + key_w - 12.0 * s,
                        y + ROW_DIP * s - 2.0 * s,
                    ),
                    pal.text,
                );
                p.text(
                    what,
                    &fonts.body,
                    px_rect(
                        cx + key_w,
                        y,
                        cx + col_w - 12.0 * s,
                        y + ROW_DIP * s - 2.0 * s,
                    ),
                    pal.text_muted,
                );
                y += ROW_DIP * s;
            }
            y += 14.0 * s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{card_rect, COLUMNS, GROUPS};
    use std::collections::HashSet;

    #[test]
    fn shortcuts_are_unique_and_every_group_is_shown() {
        let mut keys = HashSet::new();
        for (_, rows) in GROUPS {
            assert!(!rows.is_empty());
            for (k, d) in rows {
                assert!(keys.insert(*k), "duplicate shortcut {k}");
                assert!(!d.is_empty());
            }
        }
        let mut shown: Vec<usize> = COLUMNS.iter().flat_map(|c| c.iter().copied()).collect();
        shown.sort_unstable();
        assert_eq!(shown, (0..GROUPS.len()).collect::<Vec<_>>());
    }

    #[test]
    fn card_is_centered_and_bounded() {
        let (x0, y0, x1, y1) = card_rect(1600.0, 1000.0, 1.0);
        assert_eq!((x1 - x0, y1 - y0), (1000.0, 640.0));
        assert!((x0 - (1600.0 - x1)).abs() < 0.01);
        let small = card_rect(600.0, 400.0, 1.0);
        assert!(small.0 >= 0.0 && small.2 <= 600.0);
    }
}
