//! Pure geometry: toolbar buttons, column header and hit testing (physical pixels).

use luna_core::sort::SortKey;

pub const TOOLBAR_DIP: f32 = 48.0;
pub const HEADER_DIP: f32 = 30.0;
/// Action bar below the toolbar (Cut, Copy, Paste, Rename, Delete, Share, Tag).
pub const ACTIONBAR_DIP: f32 = 34.0;
pub const ROW_DIP: f32 = 32.0;
const BUTTON_DIP: f32 = 34.0;
const BUTTON_GAP_DIP: f32 = 2.0;
const EDGE_DIP: f32 = 10.0;
pub const SCROLLBAR_HIT_DIP: f32 = 16.0;
/// Status bar under the content area.
pub const STATUS_DIP: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Details,
    Grid,
    Columns,
}

impl View {
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Details => "\u{E8FD}",
            Self::Grid => "\u{F0E2}",
            Self::Columns => "\u{E8A9}",
        }
    }
}

pub const VIEWS: [View; 3] = [View::Details, View::Grid, View::Columns];

/// `(left, right)` of the thumbnail-size slider in Grid mode, left of `group_button_x`.
pub fn thumb_slider_x(width: f32, s: f32) -> (f32, f32) {
    let right = group_button_x(width, s).0 - 10.0 * s;
    (right - 88.0 * s, right)
}

/// `(left, right)` of the Group-by chip in the status bar, left of `split_button_x`.
pub fn group_button_x(width: f32, s: f32) -> (f32, f32) {
    let right = split_button_x(width, s).0 - 8.0 * s;
    (right - 136.0 * s, right)
}

/// `(left, right)` of the split-view toggle, left of the preview toggle.
pub fn split_button_x(width: f32, s: f32) -> (f32, f32) {
    let right = preview_button_x(width, s).0 - 4.0 * s;
    (right - 32.0 * s, right)
}

/// `(left, right)` of the preview-pane toggle, left of the view buttons.
pub fn preview_button_x(width: f32, s: f32) -> (f32, f32) {
    let right = view_button_x(0, width, s).0 - 10.0 * s;
    (right - 32.0 * s, right)
}

/// `(left, right)` of view button `i` at the right of a status bar `width` wide.
pub fn view_button_x(i: usize, width: f32, s: f32) -> (f32, f32) {
    let w = 32.0 * s;
    let right = width - 10.0 * s - (VIEWS.len() - 1 - i) as f32 * (w + 2.0 * s);
    (right - w, right)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Back,
    Forward,
    Up,
    Refresh,
    /// Opens the settings card (right side of the toolbar).
    Settings,
    /// Opens the keyboard shortcut reference.
    Help,
}

pub const BUTTONS: [Button; 4] = [Button::Back, Button::Forward, Button::Up, Button::Refresh];

impl Button {
    /// Segoe MDL2 Assets glyph.
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Back => "\u{E72B}",
            Self::Forward => "\u{E72A}",
            Self::Up => "\u{E74A}",
            Self::Refresh => "\u{E72C}",
            Self::Settings => "\u{E713}",
            Self::Help => "\u{E765}",
        }
    }
}

/// `(left, right)` of toolbar button `i`.
pub fn button_x(i: usize, s: f32) -> (f32, f32) {
    let left = EDGE_DIP * s + i as f32 * (BUTTON_DIP + BUTTON_GAP_DIP) * s;
    (left, left + BUTTON_DIP * s)
}

/// `(left, right)` of the theme toggle at the right edge of the toolbar.
pub fn help_button_x(width: f32, s: f32) -> (f32, f32) {
    let right = theme_button_x(width, s).0 - 4.0 * s;
    (right - 36.0 * s, right)
}

/// `(left, right)` of the theme toggle at the right edge of the toolbar.
pub fn theme_button_x(width: f32, s: f32) -> (f32, f32) {
    (width - 48.0 * s, width - 12.0 * s)
}

/// `(left, right)` of the search box, left of the theme toggle.
pub fn search_box_x(width: f32, s: f32) -> (f32, f32) {
    let right = help_button_x(width, s).0 - 6.0 * s;
    ((right - 260.0 * s).max(crumbs_x(s) + 120.0 * s), right)
}

/// `(left, right)` of the address bar (breadcrumb or typed path).
pub fn address_bar_x(width: f32, s: f32) -> (f32, f32) {
    (crumbs_x(s) - 10.0 * s, search_box_x(width, s).0 - 10.0 * s)
}

/// Where the breadcrumb starts.
pub fn crumbs_x(s: f32) -> f32 {
    button_x(BUTTONS.len() - 1, s).1 + 14.0 * s
}

pub use crate::columns::columns;
use crate::columns::{column_at, edge_at, Col};

/// "Sort by" chips shown instead of columns in the grid view: `(key, label, left, right)`.
pub fn sort_chips(s: f32) -> [(SortKey, &'static str, f32, f32); 4] {
    let mut x = 84.0 * s;
    let mut chip = |key, label, w: f32| {
        let r = (key, label, x, x + w * s);
        x += (w + 6.0) * s;
        r
    };
    [
        chip(SortKey::Name, "Name", 74.0),
        chip(SortKey::Modified, "Date modified", 124.0),
        chip(SortKey::Type, "Type", 64.0),
        chip(SortKey::Size, "Size", 60.0),
    ]
}

/// Sort chip under `x` (grid view header).
pub fn sort_chip_at(x: f32, s: f32) -> Option<SortKey> {
    sort_chips(s)
        .iter()
        .find(|c| x >= c.2 && x < c.3)
        .map(|c| c.0)
}

/// Sort key of the column header under `x` (`None` past the columns or for Attributes).
pub fn header_column(x: f32, width: f32, s: f32) -> Option<SortKey> {
    match column_at(&columns(width, s), x, s)? {
        None => Some(SortKey::Name),
        Some(col) => col.sort_key(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Button(Button),
    Crumb(usize),
    /// Empty part of the address bar: click to type a path.
    Address,
    ActionBar(crate::actionbar::Action),
    Header(SortKey),
    /// Resize grip on the left edge of a column header.
    ColumnEdge(Col),
    Scrollbar,
    List,
    /// The search box in the toolbar.
    Search,
    ViewButton(View),
    /// Tab strip: a tab, its close button or the new-tab button.
    Tab(crate::tabstrip::TabHit),
    /// Status bar toggle for Group by.
    GroupToggle,
    /// Status bar slider for Grid thumbnail size.
    ThumbSlider,
    /// Status bar toggle for the preview pane.
    PreviewToggle,
    /// Status bar toggle for split view.
    SplitToggle,
    Nothing,
}

/// Classifies a click. `crumbs` are the breadcrumb x-ranges painted last.
pub fn hit_test(x: f32, y: f32, width: f32, s: f32, crumbs: &[(f32, f32)]) -> Hit {
    let toolbar = (TOOLBAR_DIP * s).round();
    let actionbar = toolbar + (ACTIONBAR_DIP * s).round();
    let header = actionbar + (HEADER_DIP * s).round();
    if y < toolbar {
        if let Some(i) = (0..BUTTONS.len()).find(|&i| {
            let (a, b) = button_x(i, s);
            x >= a && x < b
        }) {
            return Hit::Button(BUTTONS[i]);
        }
        let (ta, tb) = theme_button_x(width, s);
        if x >= ta && x < tb {
            return Hit::Button(Button::Settings);
        }
        let (ha, hb) = help_button_x(width, s);
        if x >= ha && x < hb {
            return Hit::Button(Button::Help);
        }
        let (sa, sb) = search_box_x(width, s);
        if x >= sa && x < sb {
            return Hit::Search;
        }
        let (aa, ab) = address_bar_x(width, s);
        let in_bar = x >= aa && x < ab;
        return crumbs
            .iter()
            .position(|&(a, b)| x >= a && x < b)
            .map_or(if in_bar { Hit::Address } else { Hit::Nothing }, Hit::Crumb);
    }
    if y < actionbar {
        return crate::actionbar::hit_at(x, width, s).map_or(Hit::Nothing, Hit::ActionBar);
    }
    if y < header {
        if let Some(col) = edge_at(&columns(width, s), x, s) {
            return Hit::ColumnEdge(col);
        }
        return header_column(x, width, s).map_or(Hit::Nothing, Hit::Header);
    }
    if x >= width - SCROLLBAR_HIT_DIP * s {
        return Hit::Scrollbar;
    }
    Hit::List
}

#[cfg(test)]
mod tests {
    use super::{button_x, columns, header_column, hit_test, Button, Hit};
    use crate::columns::Col;
    use luna_core::sort::SortKey;

    #[test]
    fn sort_chips_are_ordered_and_hit() {
        let chips = super::sort_chips(1.0);
        assert!(chips.windows(2).all(|w| w[0].3 < w[1].2));
        assert_eq!(
            super::sort_chip_at(chips[2].2 + 1.0, 1.0),
            Some(SortKey::Type)
        );
        assert_eq!(super::sort_chip_at(10.0, 1.0), None);
    }

    #[test]
    fn buttons_and_crumbs_hit() {
        let (a, b) = button_x(1, 1.0);
        assert_eq!(
            hit_test((a + b) / 2.0, 20.0, 1200.0, 1.0, &[]),
            Hit::Button(Button::Forward)
        );
        assert_eq!(
            hit_test(300.0, 20.0, 1200.0, 1.0, &[(250.0, 320.0)]),
            Hit::Crumb(0)
        );
        assert_eq!(
            hit_test(600.0, 20.0, 1200.0, 1.0, &[(250.0, 320.0)]),
            Hit::Address,
            "empty bar space types a path"
        );
        let (sa, sb) = super::search_box_x(1200.0, 1.0);
        assert_eq!(
            hit_test((sa + sb) / 2.0, 20.0, 1200.0, 1.0, &[]),
            Hit::Search
        );
        assert!(sb < super::help_button_x(1200.0, 1.0).0);
        assert!(super::help_button_x(1200.0, 1.0).1 <= super::theme_button_x(1200.0, 1.0).0);
    }

    #[test]
    fn header_list_and_scrollbar_regions() {
        let c = columns(1200.0, 1.0);
        assert_eq!(
            header_column(c.get(Col::Size).unwrap().0 + 5.0, 1200.0, 1.0),
            Some(SortKey::Size)
        );
        assert_eq!(header_column(60.0, 1200.0, 1.0), Some(SortKey::Name));
        assert_eq!(
            hit_test(24.0, 65.0, 1200.0, 1.0, &[]),
            Hit::ActionBar(crate::actionbar::Action::Cut)
        );
        assert_eq!(
            hit_test(
                c.get(Col::Modified).unwrap().0 + 1.0,
                95.0,
                1200.0,
                1.0,
                &[]
            ),
            Hit::Header(SortKey::Modified)
        );
        assert_eq!(hit_test(500.0, 300.0, 1200.0, 1.0, &[]), Hit::List);
        assert_eq!(hit_test(700.0, 65.0, 1200.0, 1.0, &[]), Hit::Nothing);
        assert_eq!(hit_test(1195.0, 300.0, 1200.0, 1.0, &[]), Hit::Scrollbar);
    }
}
