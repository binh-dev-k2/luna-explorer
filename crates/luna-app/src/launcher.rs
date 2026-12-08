//! Quick launcher (Ctrl+K, or Win+Alt+E from anywhere while Luna runs): one box that
//! finds pinned and known folders, drives, recent files, typed paths and Start-menu apps.
//! Pure parts: sources, ranking, layout and painting.

use luna_render::{px_rect, rgba};
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    App,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    pub title: String,
    /// Shown under the title (the path, or "App").
    pub detail: String,
    /// What runs: a folder to open, a file or shortcut to launch.
    pub path: String,
}

/// Scores `query` against `title` with Vietnamese diacritic folding, initials (`vsc`), and typo tolerance.
pub fn score(query: &str, title: &str) -> Option<u32> {
    luna_core::fuzzy::fuzzy_score(query, title)
}

#[cfg(test)]
pub fn rank(query: &str, items: &[Item], max: usize) -> Vec<usize> {
    rank_with(query, items, max, |_| 0)
}

/// Best matches first combining match quality and caller-supplied frequency bonus.
pub fn rank_with<F>(query: &str, items: &[Item], max: usize, bonus: F) -> Vec<usize>
where
    F: Fn(&str) -> u32,
{
    let mut hits: Vec<(u32, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| {
            score(query, &it.title).map(|s| (s.saturating_add(bonus(&it.path)), i))
        })
        .collect();
    // Stable: equal scores keep source order (pins and places before apps).
    hits.sort_by(|a, b| b.0.cmp(&a.0));
    hits.into_iter().take(max).map(|(_, i)| i).collect()
}

/// Start-menu shortcuts (all users and the current user), names without ".lnk".
pub fn start_menu_apps() -> Vec<Item> {
    let mut roots = Vec::new();
    if let Some(p) = std::env::var_os("ProgramData") {
        roots.push(std::path::PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(p) = std::env::var_os("APPDATA") {
        roots.push(std::path::PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    let mut out = Vec::new();
    for root in roots {
        collect_links(&root, 0, &mut out);
    }
    out.sort_by_key(|a| a.title.to_lowercase());
    out.dedup_by(|a, b| a.title.eq_ignore_ascii_case(&b.title));
    out
}

fn collect_links(dir: &std::path::Path, depth: usize, out: &mut Vec<Item>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let path = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if depth < 3 {
                collect_links(&path, depth + 1, out);
            }
            continue;
        }
        let is_link = path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("lnk"));
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        if let (true, Some(title)) = (is_link, name) {
            // Uninstallers and help links only add noise.
            let lower = title.to_lowercase();
            if lower.contains("uninstall") || lower.ends_with(" help") {
                continue;
            }
            out.push(Item {
                kind: Kind::App,
                title,
                detail: "App".to_owned(),
                path: path.to_string_lossy().into_owned(),
            });
        }
    }
}

pub const MAX_RESULTS: usize = 8;
const CARD_W_DIP: f32 = 640.0;
const FIELD_H_DIP: f32 = 44.0;
const ROW_H_DIP: f32 = 46.0;
const FOOTER_H_DIP: f32 = 24.0;
const TOP_DIP: f32 = 90.0;

/// Card rectangle near the top of the window.
pub fn card_rect(w: f32, s: f32, rows: usize) -> (f32, f32, f32, f32) {
    let cw = (w - 40.0 * s).min(CARD_W_DIP * s);
    let x = (w - cw) / 2.0;
    let y = TOP_DIP * s;
    let h = (16.0 + FIELD_H_DIP + 10.0 + rows.max(1) as f32 * ROW_H_DIP + FOOTER_H_DIP + 8.0) * s;
    (x, y, x + cw, y + h)
}

/// The input box inside the card.
pub fn field_rect(w: f32, s: f32, rows: usize) -> (f32, f32, f32, f32) {
    let (x0, y0, x1, _) = card_rect(w, s, rows);
    (
        x0 + 14.0 * s,
        y0 + 14.0 * s,
        x1 - 14.0 * s,
        y0 + (14.0 + FIELD_H_DIP) * s,
    )
}

fn row_top(y0: f32, s: f32, i: usize) -> f32 {
    y0 + (16.0 + FIELD_H_DIP + 10.0) * s + i as f32 * ROW_H_DIP * s
}

/// Result row under a point; `Err(())` when the point is outside the card.
pub fn hit(w: f32, s: f32, rows: usize, x: f32, y: f32) -> Result<Option<usize>, ()> {
    let (x0, y0, x1, y1) = card_rect(w, s, rows);
    if x < x0 || x >= x1 || y < y0 || y >= y1 {
        return Err(());
    }
    Ok((0..rows).find(|&i| {
        let t = row_top(y0, s, i);
        y >= t && y < t + ROW_H_DIP * s
    }))
}

pub struct View<'a> {
    pub field: &'a crate::textfield::FieldView,
    pub results: Vec<&'a Item>,
    pub pinned: Vec<bool>,
    pub empty_query: bool,
    pub hot: Option<usize>,
    pub empty_hint: &'a str,
}

pub fn paint(p: &mut Painter, w: f32, h: f32, v: &View) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    p.fill(px_rect(0.0, 0.0, w, h), rgba(0, 0, 0, 0.42));
    let rows = v.results.len();
    let (x0, y0, x1, y1) = card_rect(w, s, rows);
    let card = px_rect(x0, y0, x1, y1);
    p.draw_shadow(card, 12.0 * s);
    let border = if luna_ui::palette::effects() {
        pal.stroke
    } else {
        pal.divider
    };
    p.draw_card(card, 12.0 * s, pal.overlay_bg, border);
    let (fx0, fy0, fx1, fy1) = field_rect(w, s, rows);
    crate::paint::field(p, px_rect(fx0, fy0, fx1, fy1), v.field);
    if rows == 0 {
        let t = row_top(y0, s, 0);
        p.text(
            v.empty_hint,
            &fonts.body,
            px_rect(x0 + 24.0 * s, t, x1 - 24.0 * s, t + ROW_H_DIP * s),
            pal.text_muted,
        );
        return;
    }
    for (i, item) in v.results.iter().enumerate() {
        let t = row_top(y0, s, i);
        let r = px_rect(x0 + 8.0 * s, t, x1 - 8.0 * s, t + ROW_H_DIP * s);
        if v.hot == Some(i) {
            p.fill_round(r, 6.0 * s, pal.selected);
        }
        let glyph = match item.kind {
            Kind::Folder => "\u{F12B}",
            Kind::File => "\u{E8A5}",
            Kind::App => "\u{E7FC}",
        };
        p.text(
            glyph,
            &fonts.icons,
            px_rect(x0 + 16.0 * s, t, x0 + 48.0 * s, t + ROW_H_DIP * s),
            pal.accent,
        );
        let is_pinned = v.pinned.get(i).copied().unwrap_or(false);
        let pin_reserve = if is_pinned { 28.0 * s } else { 0.0 };
        p.text_raw(
            &item.title,
            &fonts.body,
            px_rect(
                x0 + 56.0 * s,
                t + 4.0 * s,
                x1 - 20.0 * s - pin_reserve,
                t + 26.0 * s,
            ),
            pal.text,
        );
        p.text(
            &item.detail,
            &fonts.header,
            px_rect(
                x0 + 56.0 * s,
                t + 23.0 * s,
                x1 - 20.0 * s - pin_reserve,
                t + 43.0 * s,
            ),
            pal.text_muted,
        );
        if is_pinned {
            p.text(
                "\u{E718}",
                &fonts.icons,
                px_rect(x1 - 36.0 * s, t, x1 - 12.0 * s, t + ROW_H_DIP * s),
                pal.accent,
            );
        }
    }
    p.fill(
        px_rect(
            x0 + 14.0 * s,
            y1 - FOOTER_H_DIP * s - 4.0 * s,
            x1 - 14.0 * s,
            y1 - FOOTER_H_DIP * s - 3.0 * s,
        ),
        pal.divider,
    );
    let hint = if v.empty_query {
        if crate::i18n::vi() {
            "Gần đây & Đã ghim  \u{2022}  Enter Mở  \u{2022}  Ctrl+P Ghim  \u{2022}  Del Ẩn"
        } else {
            "Recent & Pinned  \u{2022}  Enter Open  \u{2022}  Ctrl+P Pin  \u{2022}  Ctrl+H Hide"
        }
    } else if crate::i18n::vi() {
        "Enter Mở  \u{2022}  Ctrl+P Ghim  \u{2022}  Ctrl+H Ẩn  \u{2022}  Esc Đóng"
    } else {
        "Enter Open  \u{2022}  Ctrl+P Pin  \u{2022}  Ctrl+H Hide  \u{2022}  Esc Close"
    };
    p.text(
        hint,
        &fonts.header,
        px_rect(
            x0 + 18.0 * s,
            y1 - FOOTER_H_DIP * s,
            x1 - 18.0 * s,
            y1 - 2.0 * s,
        ),
        pal.text_muted,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &str, kind: Kind) -> Item {
        Item {
            kind,
            title: title.into(),
            detail: String::new(),
            path: String::new(),
        }
    }

    #[test]
    fn scores_prefix_word_substring_letters() {
        let p = score("vis", "Visual Studio Code").unwrap();
        let init = score("vsc", "Visual Studio Code").unwrap();
        let w = score("stu", "Visual Studio Code").unwrap();
        let c = score("dio", "Visual Studio Code").unwrap();
        assert!(p > init && init > w && w > c);
        assert_eq!(score("xyz", "Visual Studio Code"), None);
        assert!(score("", "anything").is_some());
    }

    #[test]
    fn ranks_best_first_and_caps() {
        let items = vec![
            item("Downloads", Kind::Folder),
            item("Word", Kind::App),
            item("My docs", Kind::Folder),
            item("Documents", Kind::Folder),
        ];
        assert_eq!(rank("do", &items, 8), vec![0, 3, 2]);
        assert_eq!(
            rank("", &items, 2),
            vec![0, 1],
            "empty query lists sources in order"
        );
    }

    #[test]
    fn layout_hits_rows_and_outside() {
        let (x0, y0, x1, _) = card_rect(1200.0, 1.0, 3);
        let mid = (x0 + x1) / 2.0;
        assert_eq!(hit(1200.0, 1.0, 3, 5.0, 5.0), Err(()));
        assert_eq!(hit(1200.0, 1.0, 3, mid, y0 + 20.0), Ok(None), "input box");
        let first = row_top(y0, 1.0, 0) + 5.0;
        assert_eq!(hit(1200.0, 1.0, 3, mid, first), Ok(Some(0)));
        assert_eq!(
            hit(1200.0, 1.0, 3, mid, first + ROW_H_DIP * 2.0),
            Ok(Some(2))
        );
    }

    #[test]
    fn frequency_boosts_often_opened_match() {
        let items = vec![
            Item {
                kind: Kind::Folder,
                title: "Notes".into(),
                detail: String::new(),
                path: r"C:\Notes".into(),
            },
            Item {
                kind: Kind::Folder,
                title: "Notes".into(),
                detail: String::new(),
                path: r"D:\Notes".into(),
            },
        ];
        let ranked = rank_with("no", &items, 8, |p| if p == r"D:\Notes" { 200 } else { 0 });
        assert_eq!(ranked, vec![1, 0]);
    }
}
