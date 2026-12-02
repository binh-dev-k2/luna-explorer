//! Details-view columns: which are shown, their widths (user-resizable, persisted) and the
//! pure layout. Name takes whatever is left; the others are anchored to the right edge.

use std::cell::Cell;

use luna_core::settings::Settings;
use luna_core::sort::SortKey;
use luna_core::{format, FileEntry};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Col {
    Modified,
    Created,
    Type,
    Size,
    Tags,
    Attributes,
}

/// Left-to-right order.
pub const ALL: [Col; 6] = [
    Col::Modified,
    Col::Created,
    Col::Type,
    Col::Size,
    Col::Tags,
    Col::Attributes,
];
/// Narrow panes hide columns in this order so names stay readable.
const DROP_ORDER: [Col; 5] = [
    Col::Attributes,
    Col::Created,
    Col::Tags,
    Col::Type,
    Col::Modified,
];
const MIN_NAME_DIP: f32 = 200.0;
const GAP_DIP: f32 = 10.0;
pub const MIN_W_DIP: f32 = 50.0;
pub const MAX_W_DIP: f32 = 600.0;
/// Half-width of the grab zone on a column edge.
const EDGE_GRAB_DIP: f32 = 5.0;

impl Col {
    fn idx(self) -> usize {
        ALL.iter().position(|&c| c == self).unwrap_or(0)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Modified => "Date modified",
            Self::Created => "Date created",
            Self::Type => "Type",
            Self::Size => "Size",
            Self::Tags => "Tags",
            Self::Attributes => "Attributes",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Modified => "modified",
            Self::Created => "created",
            Self::Type => "type",
            Self::Size => "size",
            Self::Tags => "tags",
            Self::Attributes => "attributes",
        }
    }

    pub fn sort_key(self) -> Option<SortKey> {
        match self {
            Self::Modified => Some(SortKey::Modified),
            Self::Created => Some(SortKey::Created),
            Self::Type => Some(SortKey::Type),
            Self::Size => Some(SortKey::Size),
            Self::Tags | Self::Attributes => None,
        }
    }

    pub fn default_w(self) -> f32 {
        match self {
            Self::Modified | Self::Created => 150.0,
            Self::Type => 130.0,
            Self::Size => 100.0,
            Self::Tags => 84.0,
            Self::Attributes => 90.0,
        }
    }

    pub fn right_aligned(self) -> bool {
        self == Self::Size
    }

    /// Cell text for an entry.
    pub fn value(self, e: &FileEntry) -> String {
        match self {
            Self::Modified => format::filetime(e.modified),
            Self::Created => format::filetime(e.created),
            Self::Type => format::type_label(e),
            Self::Size => format::size(e),
            Self::Tags => String::new(),
            Self::Attributes => attr_letters(e.attrs),
        }
    }
}

/// "RHSA"-style letters, like Explorer's Attributes column.
pub fn attr_letters(attrs: u32) -> String {
    [
        (0x1, 'R'),
        (0x2, 'H'),
        (0x4, 'S'),
        (0x20, 'A'),
        (0x800, 'C'),
    ]
    .iter()
    .filter(|(bit, _)| attrs & bit != 0)
    .map(|&(_, c)| c)
    .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColCfg {
    /// Widths in DIP, indexed like [`ALL`].
    pub widths: [f32; 6],
    pub shown: [bool; 6],
}

impl Default for ColCfg {
    fn default() -> Self {
        Self {
            widths: ALL.map(Col::default_w),
            shown: ALL.map(|c| matches!(c, Col::Modified | Col::Type | Col::Size | Col::Tags)),
        }
    }
}

impl ColCfg {
    pub fn width(&self, c: Col) -> f32 {
        self.widths[c.idx()]
    }

    pub fn is_shown(&self, c: Col) -> bool {
        self.shown[c.idx()]
    }

    pub fn with_width(mut self, c: Col, w: f32) -> Self {
        self.widths[c.idx()] = w.clamp(MIN_W_DIP, MAX_W_DIP);
        self
    }

    pub fn toggled(mut self, c: Col) -> Self {
        self.shown[c.idx()] = !self.shown[c.idx()];
        self
    }

    pub fn load(s: &Settings) -> Self {
        let mut cfg = Self::default();
        if let Some(list) = s.get("columns") {
            cfg.shown = ALL.map(|c| list.split(',').any(|id| id.trim() == c.id()));
        }
        for c in ALL {
            if let Some(w) = s
                .get(&format!("col.{}", c.id()))
                .and_then(|v| v.parse().ok())
            {
                cfg = cfg.with_width(c, w);
            }
        }
        cfg
    }

    pub fn store(&self, s: &mut Settings) {
        let list: Vec<&str> = ALL
            .iter()
            .filter(|&&c| self.is_shown(c))
            .map(|c| c.id())
            .collect();
        s.set("columns", &list.join(","));
        for c in ALL {
            s.set(
                &format!("col.{}", c.id()),
                &format!("{}", self.width(c).round()),
            );
        }
    }
}

thread_local! {
    static CFG: Cell<ColCfg> = Cell::new(ColCfg::default());
}

/// Column setup used by layout and painting (UI thread).
pub fn cfg() -> ColCfg {
    CFG.with(Cell::get)
}

pub fn set_cfg(c: ColCfg) {
    CFG.with(|v| v.set(c));
}

/// Column x-ranges for the details view.
#[derive(Clone, Debug, PartialEq)]
pub struct Columns {
    pub icon_x: f32,
    pub name: (f32, f32),
    /// Visible columns that fit, left to right.
    pub cols: Vec<(Col, (f32, f32))>,
}

impl Columns {
    pub fn get(&self, c: Col) -> Option<(f32, f32)> {
        self.cols.iter().find(|(k, _)| *k == c).map(|(_, r)| *r)
    }
}

pub fn columns(width: f32, s: f32) -> Columns {
    columns_with(&cfg(), width, s)
}

pub fn columns_with(cfg: &ColCfg, width: f32, s: f32) -> Columns {
    let name_start = 42.0 * s;
    let right = width - 22.0 * s;
    let mut shown = cfg.shown;
    let need = |shown: &[bool; 6]| {
        ALL.iter()
            .filter(|c| shown[c.idx()])
            .map(|&c| (cfg.width(c) + GAP_DIP) * s)
            .sum::<f32>()
            + 2.0 * s
    };
    for c in DROP_ORDER {
        if right - name_start - need(&shown) >= MIN_NAME_DIP * s {
            break;
        }
        shown[c.idx()] = false;
    }
    let mut x = right;
    let mut cols = Vec::new();
    for &c in ALL.iter().rev().filter(|c| shown[c.idx()]) {
        let w = cfg.width(c) * s;
        cols.push((c, ((x - w).max(name_start), x)));
        x = (x - w - GAP_DIP * s).max(name_start);
    }
    cols.reverse();
    Columns {
        icon_x: 14.0 * s,
        name: (name_start, (x - 2.0 * s).max(name_start)),
        cols,
    }
}

/// Column whose left edge (the resize grip) is under `x`.
pub fn edge_at(c: &Columns, x: f32, s: f32) -> Option<Col> {
    c.cols
        .iter()
        .find(|(_, (a, _))| (x - (a - GAP_DIP * s / 2.0)).abs() <= EDGE_GRAB_DIP * s)
        .map(|(k, _)| *k)
}

/// Column header under `x`: `Some(None)` is the Name column.
pub fn column_at(c: &Columns, x: f32, s: f32) -> Option<Option<Col>> {
    if x < c.name.1 + GAP_DIP * s / 2.0 {
        return Some(None);
    }
    c.cols
        .iter()
        .find(|(_, (a, b))| x >= a - GAP_DIP * s / 2.0 && x < b + GAP_DIP * s / 2.0)
        .map(|(k, _)| Some(*k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_panes_drop_type_then_date() {
        let cfg = ColCfg::default();
        let wide = columns_with(&cfg, 1000.0, 1.0);
        assert_eq!(wide.cols.len(), 4);
        let mid = columns_with(&cfg, 560.0, 1.0);
        assert!(
            mid.get(Col::Tags).is_none()
                && mid.get(Col::Type).is_none()
                && mid.get(Col::Modified).is_some()
        );
        let narrow = columns_with(&cfg, 420.0, 1.0);
        assert!(narrow.get(Col::Modified).is_none());
        assert!(narrow.name.1 - narrow.name.0 > 200.0);
    }

    #[test]
    fn widths_edges_and_hits() {
        let cfg = ColCfg::default()
            .toggled(Col::Created)
            .with_width(Col::Size, 5.0);
        assert_eq!(cfg.width(Col::Size), MIN_W_DIP, "clamped");
        let c = columns_with(&cfg, 1400.0, 1.0);
        let order: Vec<Col> = c.cols.iter().map(|x| x.0).collect();
        assert_eq!(
            order,
            [Col::Modified, Col::Created, Col::Type, Col::Size, Col::Tags]
        );
        let (a, b) = c.get(Col::Type).unwrap();
        assert!((b - a - 130.0).abs() < 0.01);
        assert_eq!(edge_at(&c, a - 5.0, 1.0), Some(Col::Type));
        assert_eq!(edge_at(&c, a + 30.0, 1.0), None);
        assert_eq!(column_at(&c, a + 30.0, 1.0), Some(Some(Col::Type)));
        assert_eq!(column_at(&c, 60.0, 1.0), Some(None));
    }

    #[test]
    fn persists_and_formats() {
        let cfg = ColCfg::default()
            .toggled(Col::Attributes)
            .with_width(Col::Type, 210.0);
        let mut s = Settings::default();
        cfg.store(&mut s);
        assert_eq!(s.get("columns"), Some("modified,type,size,tags,attributes"));
        assert_eq!(ColCfg::load(&s), cfg);
        assert_eq!(ColCfg::load(&Settings::default()), ColCfg::default());
        assert_eq!(attr_letters(0x1 | 0x2 | 0x20), "RHA");
    }
}
