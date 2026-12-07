//! Virtual Recycle Bin view: column geometry, header/row painting, and sorting.

use std::ops::Range;

use crate::icons::IconCache;
use crate::paint_rows::{draw, row_band, RowStyle};
use luna_core::recycle::RecycleItem;
use luna_core::sort::{natural_cmp, SortKey};
use luna_core::{format, FileEntry};
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

/// Virtual navigation path representing the Recycle Bin inside Luna.
pub const RECYCLE_BIN: &str = "luna://recycle-bin";
/// Shell target for Windows Network Explorer.
pub const NETWORK_SHELL: &str = "shell:NetworkPlacesFolder";

/// Column x-ranges for the Recycle Bin Details view (physical pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecycleCols {
    pub icon_x: f32,
    pub name: (f32, f32),
    pub origin: (f32, f32),
    pub deleted: (f32, f32),
    pub size: (f32, f32),
}

pub fn columns(width: f32, s: f32) -> RecycleCols {
    let icon_x = 18.0 * s;
    let name_left = 42.0 * s;
    let right = (width - 22.0 * s).max(name_left + 140.0 * s);
    let gap = 10.0 * s;
    let avail = right - name_left;
    let size_w = (96.0 * s).min(avail * 0.22);
    let del_w = (152.0 * s).min(avail * 0.28);
    let size = (right - size_w, right);
    let deleted = (size.0 - gap - del_w, size.0 - gap);
    let mid = (deleted.0 - gap - name_left).max(40.0 * s);
    let name_w = (mid * 0.44).round();
    let name = (name_left, name_left + name_w);
    let origin = (name.1 + gap, (deleted.0 - gap).max(name.1 + gap + 20.0 * s));
    RecycleCols {
        icon_x,
        name,
        origin,
        deleted,
        size,
    }
}

/// Maps a header click to a Recycle Bin column sort key.
pub fn header_column(x: f32, width: f32, s: f32) -> Option<SortKey> {
    let c = columns(width, s);
    let cols = [
        (c.name.0 - 26.0 * s, c.name.1, SortKey::Name),
        (c.origin.0, c.origin.1, SortKey::Type),
        (c.deleted.0, c.deleted.1, SortKey::Modified),
        (c.size.0, c.size.1, SortKey::Size),
    ];
    cols.into_iter()
        .find(|&(x0, x1, _)| x >= x0 && x < x1)
        .map(|(_, _, k)| k)
}

pub fn paint_header(
    p: &mut Painter,
    top: f32,
    height: f32,
    width: f32,
    sort: SortKey,
    descending: bool,
    hot: Option<SortKey>,
) {
    let s = p.scale;
    let c = columns(width, s);
    let fonts = p.fonts;
    let arrow = if descending { " \u{2193}" } else { " \u{2191}" };
    let cols = [
        ("Name", c.name, SortKey::Name),
        ("Original location", c.origin, SortKey::Type),
        ("Date deleted", c.deleted, SortKey::Modified),
        ("Size", c.size, SortKey::Size),
    ];
    for (title, (x0, x1), key) in cols {
        if hot == Some(key) {
            p.fill_round(
                px_rect(x0 - 10.0 * s, top + 3.0 * s, x1, height - 3.0 * s),
                5.0 * s,
                palette().hover,
            );
        }
        let label = if key == sort {
            format!("{title}{arrow}")
        } else {
            title.to_owned()
        };
        let color = if key == sort {
            palette().text
        } else {
            palette().text_muted
        };
        p.text(&label, &fonts.header, px_rect(x0, top, x1, height), color);
    }
}

pub fn paint_rows(
    p: &mut Painter,
    icons: &IconCache,
    items: &[RecycleItem],
    entries: &[FileEntry],
    range: Range<usize>,
    st: &RowStyle,
) {
    let s = p.scale;
    let c = columns(st.width, s);
    let fonts = p.fonts;
    let pal = palette();
    for i in range {
        let (Some(it), Some(e)) = (items.get(i), entries.get(i)) else {
            break;
        };
        let top = i as f32 * st.row_h;
        let bottom = top + st.row_h;
        let band = px_rect(6.0 * s, top + 1.5 * s, st.width - 8.0 * s, bottom - 1.5 * s);
        row_band(p, band, i, st);
        if st.selection.contains(i) && st.selection.focus == Some(i) {
            p.fill_round(
                px_rect(6.0 * s, top + 9.0 * s, 9.0 * s, bottom - 9.0 * s),
                1.5 * s,
                pal.accent,
            );
        }
        let icon = 16.0 * s;
        let iy = top + (st.row_h - icon) / 2.0;
        let dest = px_rect(c.icon_x, iy, c.icon_x + icon, iy + icon);
        match icons.get(p.dc, e) {
            Some(bmp) => draw(p, &bmp, dest),
            None => crate::paint::paint_glyph(
                p,
                dest,
                crate::paint::entry_glyph(e),
                crate::paint::icon_color(e),
            ),
        }
        p.text_raw(
            &it.name,
            &fonts.body,
            px_rect(c.name.0, top, c.name.1, bottom),
            pal.text,
        );
        p.text_raw(
            &it.original_dir,
            &fonts.body,
            px_rect(c.origin.0, top, c.origin.1, bottom),
            pal.text_muted,
        );
        if it.deleted > 0 {
            p.text_raw(
                &format::filetime(it.deleted),
                &fonts.body,
                px_rect(c.deleted.0, top, c.deleted.1, bottom),
                pal.text_muted,
            );
        }
        if !it.is_dir {
            p.text_raw(
                &format::bytes(it.size),
                &fonts.body_right,
                px_rect(c.size.0, top, c.size.1, bottom),
                pal.text_muted,
            );
        }
    }
}

pub fn sort_items(items: &mut [RecycleItem], key: SortKey, descending: bool) {
    items.sort_by(|a, b| {
        let ord = match key {
            SortKey::Name => natural_cmp(&a.name, &b.name),
            SortKey::Type => natural_cmp(&a.original_dir, &b.original_dir)
                .then_with(|| natural_cmp(&a.name, &b.name)),
            SortKey::Modified | SortKey::Created => a
                .deleted
                .cmp(&b.deleted)
                .then_with(|| natural_cmp(&a.name, &b.name)),
            SortKey::Size => a
                .size
                .cmp(&b.size)
                .then_with(|| natural_cmp(&a.name, &b.name)),
        };
        if descending {
            ord.reverse()
        } else {
            ord
        }
    });
}

pub fn to_file_entry(it: &RecycleItem) -> FileEntry {
    FileEntry {
        name: it.name.clone(),
        is_dir: it.is_dir,
        size: it.size,
        modified: it.deleted,
        created: 0,
        attrs: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{columns, header_column, sort_items, to_file_entry};
    use luna_core::recycle::RecycleItem;
    use luna_core::sort::{natural_cmp, SortKey};
    use std::cmp::Ordering;

    fn item(name: &str, dir: &str, deleted: u64, size: u64) -> RecycleItem {
        RecycleItem {
            name: name.into(),
            original_dir: dir.into(),
            original_path: format!("{dir}\\{name}"),
            deleted,
            size,
            is_dir: false,
            parsing_name: format!("C:\\$Recycle.Bin\\{name}"),
        }
    }

    #[test]
    fn columns_do_not_overlap_and_hit_test() {
        let c = columns(900.0, 1.0);
        assert!(c.icon_x < c.name.0);
        assert!(c.name.1 < c.origin.0);
        assert!(c.origin.1 < c.deleted.0);
        assert!(c.deleted.1 < c.size.0);
        assert_eq!(
            header_column(c.name.0 + 4.0, 900.0, 1.0),
            Some(SortKey::Name)
        );
        assert_eq!(
            header_column(c.origin.0 + 4.0, 900.0, 1.0),
            Some(SortKey::Type)
        );
        assert_eq!(
            header_column(c.deleted.0 + 4.0, 900.0, 1.0),
            Some(SortKey::Modified)
        );
        assert_eq!(
            header_column(c.size.0 + 4.0, 900.0, 1.0),
            Some(SortKey::Size)
        );
    }

    #[test]
    fn sorts_all_recycle_columns() {
        let mut items = vec![
            item("b.txt", r"D:\Z", 200, 10),
            item("a.txt", r"C:\A", 100, 300),
            item("c.txt", r"C:\M", 300, 50),
        ];
        sort_items(&mut items, SortKey::Name, false);
        assert_ne!(
            natural_cmp(&items[0].name, &items[1].name),
            Ordering::Greater
        );
        assert_eq!(items[0].name, "a.txt");

        sort_items(&mut items, SortKey::Type, false);
        assert_eq!(items[0].original_dir, r"C:\A");
        assert_eq!(items[2].original_dir, r"D:\Z");

        sort_items(&mut items, SortKey::Modified, true);
        assert_eq!(items[0].name, "c.txt");

        sort_items(&mut items, SortKey::Size, true);
        assert_eq!(items[0].name, "a.txt");
        assert_eq!(to_file_entry(&items[0]).size, 300);
    }
}
