//! Luna's own context menu: the everyday commands drawn in the app's style, with
//! "Show more options" for the full shell menu (also Shift+right-click). Pure model, layout and
//! painting; the controller lives in `ctxmenu_ctl`.

use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Open,
    OpenWith,
    OpenNewTab,
    Terminal,
    Cut,
    Copy,
    Paste,
    Rename,
    Delete,
    Restore,
    DeletePermanent,
    EmptyRecycleBin,
    CopyPath,
    CopyName,
    Compress,
    Extract,
    Share,
    Wallpaper,
    Pin,
    Unpin,
    NewFolder,
    Refresh,
    Properties,
    More,
}

impl Act {
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::OpenWith => "Open with\u{2026}",
            Self::Compress => "Compress to ZIP",
            Self::Extract => "Extract all",
            Self::Share => "Share",
            Self::Wallpaper => "Set as desktop background",
            Self::OpenNewTab => "Open in new tab",
            Self::Terminal => "Open in Terminal",
            Self::Cut => "Cut",
            Self::Copy => "Copy",
            Self::Paste => "Paste",
            Self::Rename => "Rename",
            Self::Delete => "Delete",
            Self::Restore => "Restore",
            Self::DeletePermanent => "Delete permanently",
            Self::EmptyRecycleBin => "Empty Recycle Bin",
            Self::CopyPath => "Copy path",
            Self::CopyName => "Copy name",
            Self::Pin => "Pin to sidebar",
            Self::Unpin => "Unpin from sidebar",
            Self::NewFolder => "New folder",
            Self::Refresh => "Refresh",
            Self::Properties => "Properties",
            Self::More => "Show more options",
        }
    }

    fn keys(self) -> &'static str {
        match self {
            Self::Open => "Enter",
            Self::Terminal => "Ctrl+`",
            Self::Cut => "Ctrl+X",
            Self::Copy => "Ctrl+C",
            Self::Paste => "Ctrl+V",
            Self::Rename => "F2",
            Self::Delete | Self::DeletePermanent => "Del",
            Self::CopyPath => "Ctrl+Shift+C",
            Self::NewFolder => "Ctrl+Shift+N",
            Self::Refresh => "F5",
            Self::Properties => "Alt+Enter",
            Self::More => "Shift+F10",
            Self::OpenNewTab
            | Self::OpenWith
            | Self::CopyName
            | Self::Compress
            | Self::Extract
            | Self::Share
            | Self::Wallpaper
            | Self::Pin
            | Self::Unpin
            | Self::Restore
            | Self::EmptyRecycleBin => "",
        }
    }

    /// Segoe MDL2 Assets glyph.
    fn glyph(self) -> &'static str {
        match self {
            Self::Open => "\u{E8E5}",
            Self::OpenWith => "\u{E7AC}",
            Self::Compress => "\u{F012}",
            Self::Extract => "\u{E8B7}",
            Self::Share => "\u{E72D}",
            Self::Wallpaper => "\u{E7F4}",
            Self::OpenNewTab => "\u{E8A7}",
            Self::Terminal => "\u{E756}",
            Self::Cut => "\u{E8C6}",
            Self::Copy => "\u{E8C8}",
            Self::Paste => "\u{E77F}",
            Self::Rename => "\u{E8AC}",
            Self::Delete | Self::DeletePermanent | Self::EmptyRecycleBin => "\u{E74D}",
            Self::Restore => "\u{E777}",
            Self::CopyPath | Self::CopyName => "\u{E71B}",
            Self::Pin => "\u{E718}",
            Self::Unpin => "\u{E77A}",
            Self::NewFolder => "\u{E8F4}",
            Self::Refresh => "\u{E72C}",
            Self::Properties => "\u{E946}",
            Self::More => "\u{E712}",
        }
    }
}

/// `None` is a separator.
pub type Entry = Option<Act>;

/// What the menu is opened on.
pub struct Context {
    pub items: usize,
    /// The single selected item is a .zip / an image.
    pub zip: bool,
    pub image: bool,
    pub folder: bool,
    pub pinned: bool,
    pub can_paste: bool,
    pub background: bool,
}

/// The entries for a context, separators included.
pub fn entries(c: &Context) -> Vec<Entry> {
    let pin = if c.pinned { Act::Unpin } else { Act::Pin };
    let mut v: Vec<Entry> = Vec::new();
    if c.background {
        if c.can_paste {
            v.push(Some(Act::Paste));
        }
        v.extend([Some(Act::NewFolder), Some(Act::Refresh), None]);
        v.extend([Some(Act::Terminal), Some(Act::CopyPath), Some(pin), None]);
    } else {
        v.push(Some(Act::Open));
        if c.items == 1 && !c.folder {
            v.push(Some(Act::OpenWith));
        }
        if c.folder && c.items == 1 {
            v.extend([Some(Act::OpenNewTab), Some(Act::Terminal)]);
        }
        v.extend([None, Some(Act::Cut), Some(Act::Copy)]);
        if c.items == 1 {
            v.push(Some(Act::Rename));
        }
        v.extend([
            Some(Act::Delete),
            None,
            Some(Act::CopyPath),
            Some(Act::CopyName),
        ]);
        if c.folder && c.items == 1 {
            v.push(Some(pin));
        }
        v.push(None);
        v.push(Some(if c.zip { Act::Extract } else { Act::Compress }));
        v.push(Some(Act::Share));
        if c.image {
            v.push(Some(Act::Wallpaper));
        }
        v.push(None);
    }
    v.extend([Some(Act::Properties), Some(Act::More)]);
    v
}

/// Context menu entries shown inside Luna's Recycle Bin view.
pub fn recycle_entries(has_selection: bool) -> Vec<Entry> {
    if has_selection {
        vec![
            Some(Act::Restore),
            Some(Act::DeletePermanent),
            None,
            Some(Act::EmptyRecycleBin),
        ]
    } else {
        vec![Some(Act::Refresh), None, Some(Act::EmptyRecycleBin)]
    }
}

pub const WIDTH_DIP: f32 = 270.0;
const ROW_DIP: f32 = 32.0;
const SEP_DIP: f32 = 9.0;
const PAD_DIP: f32 = 5.0;

/// `(top, bottom)` of each entry inside the menu.
fn rows(items: &[Entry], s: f32) -> Vec<(f32, f32)> {
    let mut y = PAD_DIP * s;
    items
        .iter()
        .map(|e| {
            let h = if e.is_some() { ROW_DIP } else { SEP_DIP } * s;
            let r = (y, y + h);
            y += h;
            r
        })
        .collect()
}

/// Menu size in pixels.
pub fn size(items: &[Entry], s: f32) -> (f32, f32) {
    let h = rows(items, s).last().map_or(0.0, |r| r.1) + PAD_DIP * s;
    (WIDTH_DIP * s, h)
}

/// Top-left that keeps a `w` x `h` menu opened at `(x, y)` inside the window (flips up/left).
pub fn place(x: f32, y: f32, w: f32, h: f32, win_w: f32, win_h: f32) -> (f32, f32) {
    let px = if x + w > win_w { (x - w).max(0.0) } else { x };
    let py = if y + h > win_h { (y - h).max(0.0) } else { y };
    (px, py)
}

/// Entry under a point relative to the menu's top-left (separators don't count).
pub fn hit(items: &[Entry], s: f32, x: f32, y: f32) -> Option<usize> {
    if x < 0.0 || x >= WIDTH_DIP * s {
        return None;
    }
    rows(items, s)
        .iter()
        .position(|&(a, b)| y >= a && y < b)
        .filter(|&i| items[i].is_some())
}

/// Next selectable entry from `from` going down (`step = 1`) or up (`step = -1`).
pub fn step(items: &[Entry], from: Option<usize>, down: bool) -> Option<usize> {
    let n = items.len();
    if n == 0 {
        return None;
    }
    let mut i = from.unwrap_or(if down { n - 1 } else { 0 });
    for _ in 0..n {
        i = if down { (i + 1) % n } else { (i + n - 1) % n };
        if items[i].is_some() {
            return Some(i);
        }
    }
    None
}

pub fn paint(p: &mut Painter, items: &[Entry], hot: Option<usize>, w: f32, h: f32) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let bg = luna_render::Color {
        a: 1.0,
        ..pal.overlay_bg
    };
    p.fill_round(px_rect(0.0, 0.0, w, h), 8.0 * s, bg);
    p.stroke_round(
        px_rect(0.5 * s, 0.5 * s, w - 0.5 * s, h - 0.5 * s),
        8.0 * s,
        pal.divider,
        1.0 * s,
    );
    for (i, (&(top, bottom), entry)) in rows(items, s).iter().zip(items).enumerate() {
        let Some(act) = entry else {
            let mid = ((top + bottom) / 2.0).round();
            p.fill(px_rect(12.0 * s, mid, w - 12.0 * s, mid + 1.0), pal.divider);
            continue;
        };
        if hot == Some(i) {
            p.fill_round(
                px_rect(4.0 * s, top, w - 4.0 * s, bottom),
                5.0 * s,
                pal.hover,
            );
        }
        let color = if matches!(
            *act,
            Act::Delete | Act::DeletePermanent | Act::EmptyRecycleBin
        ) {
            pal.danger
        } else {
            pal.accent
        };
        p.text(
            act.glyph(),
            &fonts.icons,
            px_rect(10.0 * s, top, 36.0 * s, bottom),
            color,
        );
        p.text(
            act.label(),
            &fonts.body,
            px_rect(42.0 * s, top, w - 12.0 * s, bottom),
            pal.text,
        );
        p.text_raw(
            act.keys(),
            &fonts.body_right,
            px_rect(42.0 * s, top, w - 14.0 * s, bottom),
            pal.text_muted,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(items: usize, folder: bool, background: bool) -> Context {
        Context {
            items,
            zip: false,
            image: false,
            folder,
            pinned: false,
            can_paste: true,
            background,
        }
    }

    #[test]
    fn entries_fit_the_selection() {
        let file = entries(&ctx(1, false, false));
        assert!(file.contains(&Some(Act::Rename)));
        assert!(!file.contains(&Some(Act::OpenNewTab)) && !file.contains(&Some(Act::Paste)));
        let folder = entries(&ctx(1, true, false));
        assert!(folder.contains(&Some(Act::Pin)) && folder.contains(&Some(Act::OpenNewTab)));
        let many = entries(&ctx(3, false, false));
        assert!(!many.contains(&Some(Act::Rename)));
        let bg = entries(&ctx(0, false, true));
        assert_eq!(bg[0], Some(Act::Paste));
        assert_eq!(
            bg.last(),
            Some(&Some(Act::More)),
            "shell menu is always last"
        );
        let rb_sel = recycle_entries(true);
        assert!(rb_sel.contains(&Some(Act::Restore)));
        assert!(rb_sel.contains(&Some(Act::DeletePermanent)));
        assert!(rb_sel.contains(&Some(Act::EmptyRecycleBin)));
        let rb_bg = recycle_entries(false);
        assert!(!rb_bg.contains(&Some(Act::Restore)));
        assert!(rb_bg.contains(&Some(Act::EmptyRecycleBin)));
    }

    #[test]
    fn layout_hits_and_keyboard_steps() {
        let items = vec![Some(Act::Open), None, Some(Act::Copy)];
        let (w, h) = size(&items, 1.0);
        assert_eq!(w, WIDTH_DIP);
        assert_eq!(h, PAD_DIP * 2.0 + ROW_DIP * 2.0 + SEP_DIP);
        assert_eq!(hit(&items, 1.0, 20.0, PAD_DIP + 5.0), Some(0));
        assert_eq!(
            hit(&items, 1.0, 20.0, PAD_DIP + ROW_DIP + 2.0),
            None,
            "separator"
        );
        assert_eq!(step(&items, None, true), Some(0));
        assert_eq!(step(&items, Some(0), true), Some(2), "skips the separator");
        assert_eq!(step(&items, Some(0), false), Some(2), "wraps");
        assert_eq!(
            place(900.0, 700.0, 270.0, 200.0, 1000.0, 800.0),
            (630.0, 500.0)
        );
        assert_eq!(place(10.0, 10.0, 270.0, 200.0, 1000.0, 800.0), (10.0, 10.0));
    }
}
