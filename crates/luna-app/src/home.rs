//! Home page (Luna layout): page title + greeting, Pinned folders as a tile grid and Drives
//! side by side, then Recent files across the full width. Real shell icons throughout.

use luna_core::format;
use luna_core::places::{Drive, DriveKind, Place, PlaceKind};
use luna_core::recent::RecentItem;
use luna_core::FileEntry;
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;

use crate::icons::IconCache;

#[path = "home_paint.rs"]
mod paint;
pub use paint::{paint, Header};

/// Virtual location of the Home page (never a real file system path).
pub const HOME: &str = "::home";

const PAD_DIP: f32 = 32.0;
const HERO_DIP: f32 = 84.0;
const GROUP_TITLE_DIP: f32 = 34.0;
const TILE_H_DIP: f32 = 60.0;
const DRIVE_ROW_DIP: f32 = 66.0;
const RECENT_ROW_DIP: f32 = 40.0;
const GAP_DIP: f32 = 12.0;
const SECTION_GAP_DIP: f32 = 28.0;
const TWO_COLUMN_DIP: f32 = 860.0;

#[derive(Clone, Debug, PartialEq)]
pub enum CardKind {
    Place(PlaceKind),
    Drive(DriveKind),
    Recent { is_dir: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub kind: CardKind,
    pub label: String,
    pub detail: String,
    pub extra: String,
    pub usage: Option<f32>,
    pub path: String,
    pub rect: (f32, f32, f32, f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: &'static str,
    pub title_y: f32,
    pub rect: (f32, f32, f32, f32),
    /// Draw a filled group container behind the rows.
    pub boxed: bool,
}

pub struct Input<'a> {
    pub places: &'a [Place],
    pub drives: &'a [Drive],
    pub recent: &'a [RecentItem],
    pub now: u64,
}

fn place_tiles(inp: &Input, x0: f32, x1: f32, y: f32, s: f32, cards: &mut Vec<Card>) -> f32 {
    let gap = GAP_DIP * s;
    let cols = if x1 - x0 >= 560.0 * s { 3 } else { 2 };
    let w = (x1 - x0 - gap * (cols - 1) as f32) / cols as f32;
    let h = TILE_H_DIP * s;
    let mut bottom = y;
    for (i, p) in inp.places.iter().enumerate() {
        let (c, r) = (i % cols, i / cols);
        let tx = x0 + c as f32 * (w + gap);
        let ty = y + r as f32 * (h + gap);
        cards.push(Card {
            kind: CardKind::Place(p.kind),
            label: p.label.to_owned(),
            detail: String::new(),
            extra: String::new(),
            usage: None,
            path: p.path.clone(),
            rect: (tx, ty, tx + w, ty + h),
        });
        bottom = ty + h;
    }
    bottom
}

fn drive_rows(inp: &Input, x0: f32, x1: f32, y: f32, s: f32, cards: &mut Vec<Card>) -> f32 {
    let h = DRIVE_ROW_DIP * s;
    let mut ty = y;
    for d in inp.drives {
        let detail = if d.total > 0 {
            format!(
                "{} free of {}",
                format::bytes(d.free),
                format::bytes(d.total)
            )
        } else {
            String::new()
        };
        cards.push(Card {
            kind: CardKind::Drive(d.kind),
            label: d.title(),
            detail,
            extra: String::new(),
            usage: d.used_fraction(),
            path: d.root.clone(),
            rect: (x0, ty, x1, ty + h),
        });
        ty += h;
    }
    ty
}

fn recent_rows(
    inp: &Input,
    x0: f32,
    x1: f32,
    y: f32,
    max_y: f32,
    s: f32,
    cards: &mut Vec<Card>,
) -> f32 {
    let h = RECENT_ROW_DIP * s;
    let mut ty = y;
    for r in inp.recent {
        if ty + h > max_y {
            break;
        }
        let folder = parent_label(&r.target);
        cards.push(Card {
            kind: CardKind::Recent { is_dir: r.is_dir },
            label: r.name.clone(),
            detail: folder,
            extra: format::relative(r.used, inp.now),
            usage: None,
            path: r.target.clone(),
            rect: (x0, ty, x1, ty + h),
        });
        ty += h;
    }
    ty
}

/// Containing folder for display; drive roots keep their backslash (`D:\`).
fn parent_label(target: &str) -> String {
    let parent = target
        .trim_end_matches('\\')
        .rsplit_once('\\')
        .map(|(d, _)| d)
        .unwrap_or_default();
    if parent.ends_with(':') {
        format!("{parent}\\")
    } else {
        parent.to_owned()
    }
}

/// Lays out the page for a content area of `width` x `height` pixels.
pub fn build(inp: &Input, width: f32, height: f32, s: f32) -> (Vec<Card>, Vec<Section>) {
    let pad = PAD_DIP * s;
    let usable = (width - 2.0 * pad).max(240.0 * s);
    let two = usable >= TWO_COLUMN_DIP * s;
    let gap = SECTION_GAP_DIP * s;
    let left_w = if two { (usable - gap) * 0.58 } else { usable };
    let (lx0, lx1) = (pad, pad + left_w);
    let (rx0, rx1) = if two {
        (lx1 + gap, pad + usable)
    } else {
        (pad, pad + usable)
    };
    let (mut cards, mut sections) = (Vec::new(), Vec::new());
    let top = pad + HERO_DIP * s;
    let title = GROUP_TITLE_DIP * s;

    let pinned_bottom = place_tiles(inp, lx0, lx1, top + title, s, &mut cards);
    if !inp.places.is_empty() {
        sections.push(Section {
            title: "Pinned",
            title_y: top,
            rect: (lx0, top + title, lx1, pinned_bottom),
            boxed: false,
        });
    }
    let drives_top = if two { top } else { pinned_bottom + gap };
    let drives_bottom = drive_rows(inp, rx0, rx1, drives_top + title, s, &mut cards);
    if !inp.drives.is_empty() {
        sections.push(Section {
            title: "Drives",
            title_y: drives_top,
            rect: (rx0, drives_top + title, rx1, drives_bottom),
            boxed: true,
        });
    }
    let recent_top = pinned_bottom.max(drives_bottom) + gap;
    let recent_bottom = recent_rows(
        inp,
        pad,
        pad + usable,
        recent_top + title,
        height - pad,
        s,
        &mut cards,
    );
    if recent_bottom > recent_top + title {
        sections.push(Section {
            title: "Recent files",
            title_y: recent_top,
            rect: (pad, recent_top + title, pad + usable, recent_bottom),
            boxed: true,
        });
    }
    (cards, sections)
}

pub fn hit(cards: &[Card], x: f32, y: f32) -> Option<usize> {
    cards
        .iter()
        .position(|c| x >= c.rect.0 && x < c.rect.2 && y >= c.rect.1 && y < c.rect.3)
}

/// Time-of-day greeting for the page subtitle.
pub fn greeting(hour: u16) -> &'static str {
    match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    }
}

#[cfg(test)]
mod tests {
    use super::{build, greeting, hit, CardKind, Input};
    use luna_core::places::{Drive, DriveKind, Place, PlaceKind};
    use luna_core::recent::RecentItem;

    fn input<'a>(places: &'a [Place], drives: &'a [Drive], recent: &'a [RecentItem]) -> Input<'a> {
        Input {
            places,
            drives,
            recent,
            now: 1_000_000_000_000,
        }
    }

    fn sample() -> (Vec<Place>, Vec<Drive>, Vec<RecentItem>) {
        let places = (0..6)
            .map(|i| Place {
                kind: PlaceKind::Desktop,
                label: "Desktop",
                path: format!(r"C:\p{i}"),
            })
            .collect();
        let drives = vec![Drive {
            root: r"C:\".into(),
            label: "OS".into(),
            kind: DriveKind::Fixed,
            total: 10,
            free: 1,
        }];
        let recent = (0..30)
            .map(|i| RecentItem {
                name: format!("f{i}.txt"),
                target: format!(r"D:\docs\f{i}.txt"),
                is_dir: false,
                used: 1,
            })
            .collect();
        (places, drives, recent)
    }

    #[test]
    fn wide_layout_puts_drives_beside_pinned_and_limits_recent_to_height() {
        let (p, d, r) = sample();
        let (cards, sections) = build(&input(&p, &d, &r), 1400.0, 900.0, 1.0);
        let drive = cards
            .iter()
            .find(|c| matches!(c.kind, CardKind::Drive(_)))
            .unwrap();
        assert!(drive.rect.0 > cards[0].rect.2, "drives right of pinned");
        let recent: Vec<_> = cards
            .iter()
            .filter(|c| matches!(c.kind, CardKind::Recent { .. }))
            .collect();
        assert!(
            !recent.is_empty() && recent.len() < 30,
            "recent rows clipped to the window"
        );
        assert!(recent.last().unwrap().rect.3 <= 900.0);
        assert_eq!(recent[0].detail, r"D:\docs");
        assert_eq!(sections.len(), 3);
    }

    #[test]
    fn narrow_layout_stacks_and_hits() {
        let (p, d, r) = sample();
        let (cards, _) = build(&input(&p, &d, &r), 700.0, 2000.0, 1.0);
        let drive = cards
            .iter()
            .position(|c| matches!(c.kind, CardKind::Drive(_)))
            .unwrap();
        assert!(cards[drive].rect.1 > cards[5].rect.3, "drives below pinned");
        let c = &cards[drive];
        assert_eq!(
            hit(
                &cards,
                (c.rect.0 + c.rect.2) / 2.0,
                (c.rect.1 + c.rect.3) / 2.0
            ),
            Some(drive)
        );
        assert_eq!(super::parent_label(r"D:\Download"), r"D:\");
        assert_eq!(super::parent_label(r"D:\a\b.txt"), r"D:\a");
        assert_eq!(greeting(9), "Good morning");
        assert_eq!(greeting(20), "Good evening");
    }
}
