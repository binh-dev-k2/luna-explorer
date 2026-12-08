//! Filter popover geometry, hit testing, virtualized checklist rendering, and unit tests.

#[path = "filter_ui_paint.rs"]
mod paint_mod;

pub use paint_mod::paint;

use crate::i18n::ts;
use luna_core::file_category::{CategoryStats, FileCategory, FilterSpec, CATEGORIES};
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

pub const POPUP_W_DIP: f32 = 264.0;
pub(super) const TAB_H_DIP: f32 = 34.0;
pub(super) const ROW_H_DIP: f32 = 28.0;
const MAX_ROWS: usize = 10;
pub(super) const FOOTER_H_DIP: f32 = 66.0;
pub(super) const PAD_DIP: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FilterTab {
    #[default]
    Category,
    Type,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterHit {
    Tab(FilterTab),
    AllCategories,
    Category(FileCategory),
    Extension(usize),
    SaveFolder,
    ClearFilters,
}

#[derive(Clone, Debug)]
pub enum FilterRow {
    All(usize),
    Category {
        cat: FileCategory,
        count: usize,
        checked: bool,
    },
    Extension {
        ext: String,
        count: usize,
        checked: bool,
    },
}

#[derive(Clone, Debug)]
pub struct FilterPopup {
    pub x: f32,
    pub y: f32,
    pub tab: FilterTab,
    pub scroll: f32,
    pub hover: Option<FilterHit>,
    pub saved_flash: bool,
}

pub fn build_rows(tab: FilterTab, stats: &CategoryStats, spec: &FilterSpec) -> Vec<FilterRow> {
    match tab {
        FilterTab::Category => {
            let mut rows = vec![FilterRow::All(stats.total)];
            for &cat in &CATEGORIES {
                let count = stats.count_of(cat);
                let checked = spec.has_category(cat);
                if count > 0 || checked {
                    rows.push(FilterRow::Category {
                        cat,
                        count,
                        checked,
                    });
                }
            }
            rows
        }
        FilterTab::Type => stats
            .extensions
            .iter()
            .map(|(ext, count)| FilterRow::Extension {
                ext: ext.clone(),
                count: *count,
                checked: spec.has_extension(ext),
            })
            .collect(),
    }
}

pub fn list_height(n_rows: usize, s: f32) -> f32 {
    let vis = n_rows.clamp(2, MAX_ROWS) as f32;
    vis * ROW_H_DIP * s
}

pub fn popup_size(n_rows: usize, s: f32) -> (f32, f32) {
    let w = (POPUP_W_DIP * s).round();
    let h = ((TAB_H_DIP + PAD_DIP * 2.0 + FOOTER_H_DIP) * s + list_height(n_rows, s)).round();
    (w, h)
}

pub fn max_scroll(n_rows: usize, s: f32) -> f32 {
    let total = n_rows as f32 * ROW_H_DIP * s;
    (total - list_height(n_rows, s)).max(0.0)
}

pub fn hit_test(
    pop: &FilterPopup,
    rows: &[FilterRow],
    can_save: bool,
    spec_empty: bool,
    x: f32,
    y: f32,
    s: f32,
) -> Option<FilterHit> {
    let (w, h) = popup_size(rows.len(), s);
    if x < pop.x || x >= pop.x + w || y < pop.y || y >= pop.y + h {
        return None;
    }
    let (lx, ly) = (x - pop.x, y - pop.y);
    let tab_bot = (PAD_DIP + TAB_H_DIP) * s;
    if ly >= PAD_DIP * s && ly < tab_bot {
        return Some(if lx < w * 0.5 {
            FilterHit::Tab(FilterTab::Category)
        } else {
            FilterHit::Tab(FilterTab::Type)
        });
    }
    let list_top = tab_bot + 4.0 * s;
    let list_h = list_height(rows.len(), s);
    let list_bot = list_top + list_h;
    if ly >= list_top && ly < list_bot {
        let idx = ((ly - list_top + pop.scroll) / (ROW_H_DIP * s)).floor() as usize;
        return match rows.get(idx)? {
            FilterRow::All(_) => Some(FilterHit::AllCategories),
            FilterRow::Category { cat, .. } => Some(FilterHit::Category(*cat)),
            FilterRow::Extension { .. } => Some(FilterHit::Extension(idx)),
        };
    }
    let foot_top = list_bot + 6.0 * s;
    let row_h = (FOOTER_H_DIP - 6.0) * 0.5 * s;
    if ly >= foot_top && ly < foot_top + row_h && can_save {
        return Some(FilterHit::SaveFolder);
    }
    if ly >= foot_top + row_h && ly < foot_top + row_h * 2.0 && !spec_empty {
        return Some(FilterHit::ClearFilters);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use luna_core::FileEntry;

    #[test]
    fn filter_popup_hit_tests_tabs_rows_scroll_and_footer() {
        let stats = CategoryStats::compute(&[
            FileEntry::new("font.ttf".into(), false, 1, 0, 0, 0),
            FileEntry::new("pic.png".into(), false, 1, 0, 0, 0),
        ]);
        let rows = build_rows(FilterTab::Category, &stats, &FilterSpec::default());
        assert_eq!(rows.len(), 3);
        let pop = FilterPopup {
            x: 100.0,
            y: 50.0,
            tab: FilterTab::Category,
            scroll: 0.0,
            hover: None,
            saved_flash: false,
        };
        assert_eq!(
            hit_test(&pop, &rows, true, false, 150.0, 65.0, 1.0),
            Some(FilterHit::Tab(FilterTab::Category))
        );
        assert_eq!(
            hit_test(&pop, &rows, true, false, 280.0, 65.0, 1.0),
            Some(FilterHit::Tab(FilterTab::Type))
        );
        let list_y = 50.0 + PAD_DIP + TAB_H_DIP + 4.0;
        assert_eq!(
            hit_test(&pop, &rows, true, false, 150.0, list_y + 5.0, 1.0),
            Some(FilterHit::AllCategories)
        );
        assert_eq!(
            hit_test(
                &pop,
                &rows,
                true,
                false,
                150.0,
                list_y + ROW_H_DIP + 5.0,
                1.0
            ),
            Some(FilterHit::Category(FileCategory::ImagesAndGraphics))
        );
        let foot_y = list_y + list_height(rows.len(), 1.0) + 6.0;
        assert_eq!(
            hit_test(&pop, &rows, true, false, 150.0, foot_y + 5.0, 1.0),
            Some(FilterHit::SaveFolder)
        );
        assert_eq!(
            hit_test(&pop, &rows, true, false, 150.0, foot_y + 35.0, 1.0),
            Some(FilterHit::ClearFilters)
        );
    }
}
