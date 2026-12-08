//! Virtual row mapping and painting for grouped Details and Grid views.

use std::collections::HashSet;

use crate::grid::GridGeom;
use luna_core::group::{partition, GroupBy, GroupSection};
use luna_core::search_query::{partition_search_groups, SearchQuery};
use luna_core::FileEntry;
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VRow {
    Header {
        key: String,
        label: String,
        count: usize,
        collapsed: bool,
    },
    Item(usize),
    GridRow(Vec<usize>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupLayout {
    pub rows: Vec<VRow>,
    pub entry_to_vrow: Vec<Option<usize>>,
}

impl GroupLayout {
    pub fn header_at(&self, row: usize) -> Option<&str> {
        match self.rows.get(row) {
            Some(VRow::Header { key, .. }) => Some(key.as_str()),
            _ => None,
        }
    }

    pub fn entry_at_xy(
        &self,
        row: usize,
        grid: &GridGeom,
        (lx, y_in_row): (f32, f32),
        (list_w, row_h, s): (f32, f32, f32),
    ) -> Option<usize> {
        match self.rows.get(row)? {
            VRow::Header { .. } => None,
            VRow::Item(i) => {
                crate::paint_rows::detail_row_hit((lx, y_in_row), (list_w, row_h, s)).then_some(*i)
            }
            VRow::GridRow(items) => grid
                .col_at_xy(lx, y_in_row)
                .and_then(|c| items.get(c).copied()),
        }
    }

    #[cfg(test)]
    pub fn entry_at(&self, row: usize, grid: &GridGeom, lx: f32) -> Option<usize> {
        self.entry_at_xy(
            row,
            grid,
            (lx, grid.tile_h * 0.5),
            (1000.0, grid.tile_h, 1.0),
        )
    }
}

pub fn build(
    entries: &[FileEntry],
    by: GroupBy,
    collapsed: &HashSet<String>,
    grid_cols: Option<usize>,
    today_start_ft: u64,
) -> GroupLayout {
    build_from_sections(
        partition(entries, by, today_start_ft),
        entries.len(),
        collapsed,
        grid_cols,
    )
}

pub fn build_search(
    entries: &[FileEntry],
    query: &SearchQuery,
    collapsed: &HashSet<String>,
    grid_cols: Option<usize>,
) -> GroupLayout {
    build_from_sections(
        partition_search_groups(entries, query),
        entries.len(),
        collapsed,
        grid_cols,
    )
}

fn build_from_sections(
    sections: Vec<GroupSection>,
    entry_len: usize,
    collapsed: &HashSet<String>,
    grid_cols: Option<usize>,
) -> GroupLayout {
    let mut rows = Vec::new();
    let mut entry_to_vrow = vec![None; entry_len];
    for sec in sections {
        let is_collapsed = collapsed.contains(&sec.key);
        let count = sec.indices.len();
        rows.push(VRow::Header {
            key: sec.key,
            label: sec.label,
            count,
            collapsed: is_collapsed,
        });
        if is_collapsed {
            continue;
        }
        match grid_cols {
            None => {
                for i in sec.indices {
                    let vr = rows.len();
                    rows.push(VRow::Item(i));
                    entry_to_vrow[i] = Some(vr);
                }
            }
            Some(cols) => {
                for chunk in sec.indices.chunks(cols.max(1)) {
                    let vr = rows.len();
                    for &i in chunk {
                        entry_to_vrow[i] = Some(vr);
                    }
                    rows.push(VRow::GridRow(chunk.to_vec()));
                }
            }
        }
    }
    GroupLayout {
        rows,
        entry_to_vrow,
    }
}

pub fn paint_header(
    p: &mut Painter,
    top: f32,
    bottom: f32,
    width: f32,
    label: &str,
    count: usize,
    collapsed: bool,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let title = if crate::i18n::vi() {
        crate::i18n::translate(label).unwrap_or_else(|| label.to_owned())
    } else {
        label.to_owned()
    };
    let text = format!("{title} ({count})");
    let chevron = if collapsed { "\u{E76C}" } else { "\u{E70D}" };
    p.fill(
        px_rect(6.0 * s, top + 2.0 * s, width - 8.0 * s, bottom - 2.0 * s),
        pal.surface,
    );
    p.text(
        chevron,
        &fonts.icons,
        px_rect(12.0 * s, top, 32.0 * s, bottom),
        pal.accent,
    );
    p.text_raw(
        &text,
        &fonts.header,
        px_rect(34.0 * s, top, width - 16.0 * s, bottom),
        pal.text,
    );
    p.fill(
        px_rect(12.0 * s, bottom - 1.0, width - 12.0 * s, bottom),
        pal.divider,
    );
}

#[cfg(test)]
mod tests {
    use super::{build, VRow};
    use crate::grid::{GridGeom, DEFAULT_THUMB_DIP};
    use luna_core::group::GroupBy;
    use luna_core::FileEntry;
    use std::collections::HashSet;

    fn file(name: &str, size: u64) -> FileEntry {
        FileEntry::new(name.into(), false, size, 100, 100, 0x20)
    }

    #[test]
    fn builds_details_and_grid_groups_with_collapse() {
        let entries = vec![
            file("a.txt", 10),
            file("b.txt", 20),
            file("c.txt", 30),
            file("big.bin", 200 * 1024 * 1024),
        ];
        let mut collapsed = HashSet::new();
        let details = build(&entries, GroupBy::Size, &collapsed, None, 0);
        assert!(matches!(details.rows[0], VRow::Header { count: 3, .. }));
        assert_eq!(details.entry_to_vrow[0], Some(1));
        assert_eq!(details.entry_to_vrow[3], Some(5));

        collapsed.insert("size:small".into());
        let g = GridGeom::new(500.0, 1.0, DEFAULT_THUMB_DIP);
        let grid_col = build(&entries, GroupBy::Size, &collapsed, Some(2), 0);
        assert_eq!(grid_col.entry_to_vrow[0], None);
        assert_eq!(grid_col.entry_to_vrow[3], Some(2));
        assert_eq!(grid_col.entry_at(0, &g, g.left + 10.0), None);
        assert_eq!(grid_col.entry_at(2, &g, g.left + 10.0), Some(3));
    }
}
