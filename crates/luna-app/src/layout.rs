//! Pure geometry: toolbar buttons, column header and hit testing (physical pixels).

use crate::display::Density;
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

/// Single source of truth for Details / Columns row height (DIPs) by display density.
pub const fn row_dip(density: Density) -> f32 {
    match density {
        Density::Compact => 26.0,
        Density::Normal => ROW_DIP,
        Density::Spacious => 40.0,
    }
}

/// Details / Columns row height in physical pixels for `density` and DPI `scale`.
pub fn row_height_px(density: Density, scale: f32) -> f32 {
    (row_dip(density) * scale).round()
}

/// Toolbar height (DIPs) by display density.
pub const fn toolbar_dip(density: Density) -> f32 {
    match density {
        Density::Compact => 40.0,
        Density::Normal => TOOLBAR_DIP,
        Density::Spacious => 56.0,
    }
}

/// Vertical padding (DIPs) inside the toolbar by display density.
pub const fn toolbar_pad_dip(density: Density) -> f32 {
    match density {
        Density::Compact => 4.0,
        Density::Normal => 7.0,
        Density::Spacious => 10.0,
    }
}

/// Sidebar row heights `(place, section, drive)` in DIPs by display density.
pub const fn sidebar_dips(density: Density) -> (f32, f32, f32) {
    match density {
        Density::Compact => (26.0, 24.0, 46.0),
        Density::Normal => (32.0, 30.0, 52.0),
        Density::Spacious => (38.0, 34.0, 58.0),
    }
}

/// New scroll offset after a row-height change, anchoring the focused row on screen when visible
/// and falling back to the first visible row otherwise.
pub fn preserved_scroll_offset(
    old_offset: f32,
    old_row_h: f32,
    new_row_h: f32,
    old_view_h: f32,
    focus_vrow: Option<usize>,
) -> f32 {
    if old_row_h <= 0.0 || new_row_h <= 0.0 {
        return 0.0;
    }
    if let Some(row) = focus_vrow {
        let rel_y = row as f32 * old_row_h - old_offset;
        if rel_y + old_row_h > 0.0 && rel_y < old_view_h {
            return (row as f32 * new_row_h - rel_y).max(0.0);
        }
    }
    ((old_offset / old_row_h) * new_row_h).max(0.0)
}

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

/// `(left, right)` of the Tasks badge pill in the status bar, left of slider or group toggle.
pub fn tasks_button_x(width: f32, s: f32, show_slider: bool) -> (f32, f32) {
    let right = if show_slider {
        thumb_slider_x(width, s).0 - 10.0 * s
    } else {
        group_button_x(width, s).0 - 8.0 * s
    };
    (right - 88.0 * s, right)
}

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

/// `(left, right)` of the scope picker button inside the right edge of the search box.
pub fn search_scope_x(width: f32, s: f32) -> (f32, f32) {
    let (_, sb) = search_box_x(width, s);
    (sb - 28.0 * s, sb)
}

/// `(left, right)` of the address bar (breadcrumb or typed path).
pub fn address_bar_x(width: f32, s: f32) -> (f32, f32) {
    (
        button_x(BUTTONS.len() - 1, s).1 + 4.0 * s,
        search_box_x(width, s).0 - 10.0 * s,
    )
}

/// `(left, right)` of the root Super Menu trigger inside the left edge of the address bar.
pub fn super_menu_x(s: f32) -> (f32, f32) {
    let left = button_x(BUTTONS.len() - 1, s).1 + 7.0 * s;
    (left, left + 26.0 * s)
}

/// Where the breadcrumb starts (after the Super Menu chip inside the address bar).
pub fn crumbs_x(s: f32) -> f32 {
    super_menu_x(s).1 + 10.0 * s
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
    /// Root drive/places dropdown trigger at the left end of the address bar ("Super Menu").
    SuperMenu,
    Crumb(usize),
    /// Empty part of the address bar: click to type a path.
    Address,
    ActionBar(crate::actionbar::Action),
    FilterToggle,
    Header(SortKey),
    /// Resize grip on the left edge of a column header.
    ColumnEdge(Col),
    Scrollbar,
    List,
    /// The search box in the toolbar.
    Search,
    /// The scope dropdown inside the search box.
    SearchScope,
    ViewButton(View),
    /// Tab strip: a tab, its close button or the new-tab button.
    Tab(crate::tabstrip::TabHit),
    /// Status bar toggle for Group by.
    GroupToggle,
    /// Status bar toggle for the floating Tasks popover.
    TasksToggle,
    /// Status bar slider for Grid thumbnail size.
    ThumbSlider,
    /// Status bar toggle for the preview pane.
    PreviewToggle,
    /// Close button in the top-right corner of the preview pane.
    PreviewClose,
    /// Interactive interior of the preview pane.
    PreviewArea,
    /// Status bar toggle for split view.
    SplitToggle,
    Nothing,
}

/// Classifies a click. `crumbs` are the breadcrumb x-ranges painted last.
pub fn hit_test(x: f32, y: f32, width: f32, s: f32, crumbs: &[(f32, f32)]) -> Hit {
    let toolbar = (toolbar_dip(crate::display::opts().density) * s).round();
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
        let (sca, scb) = search_scope_x(width, s);
        if x >= sca && x < scb {
            return Hit::SearchScope;
        }
        if x >= sa && x < sb {
            return Hit::Search;
        }
        let (aa, ab) = address_bar_x(width, s);
        let (sma, smb) = super_menu_x(s);
        if x >= sma && x < smb {
            return Hit::SuperMenu;
        }
        let in_bar = x >= aa && x < ab;
        return crumbs
            .iter()
            .position(|&(a, b)| x >= a && x < b)
            .map_or(if in_bar { Hit::Address } else { Hit::Nothing }, Hit::Crumb);
    }
    if y < actionbar {
        if crate::actionbar::filter_hit(x, width, s) {
            return Hit::FilterToggle;
        }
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

/// Vertical chrome band coordinates `(content_top, toolbar_y, status_y, list_height)`
/// for top vs bottom toolbar placement.
pub fn chrome_vertical_bands(
    height: u32,
    tabs_h: u32,
    toolbar_row_h: u32,
    header_h: u32,
    status_h: u32,
    toolbar_bottom: bool,
) -> (u32, u32, u32, u32) {
    let toolbar_h = tabs_h + toolbar_row_h;
    if toolbar_bottom {
        let toolbar_y = height.saturating_sub(toolbar_row_h);
        let status_y = toolbar_y.saturating_sub(status_h);
        let list_h = status_y.saturating_sub(tabs_h + header_h);
        (tabs_h, toolbar_y, status_y, list_h)
    } else {
        let status_y = height.saturating_sub(status_h);
        let list_h = status_y.saturating_sub(toolbar_h + header_h);
        (toolbar_h, tabs_h, status_y, list_h)
    }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
