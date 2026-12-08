//! Luna's own context menu: the everyday commands drawn in the app's style, with
//! "Show more options" for the full shell menu (also Shift+right-click). Pure model, layout and
//! painting; the controller lives in `ctxmenu_ctl`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Open,
    OpenWith,
    RunAsAdmin,
    OpenNewTab,
    OpenInOtherPane,
    OpenContaining,
    HideResult,
    CopyAllPaths,
    ExportResults,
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
    AddToBookmarks,
    AddToTags,
    Extensions,
    Share,
    Wallpaper,
    Pin,
    Unpin,
    PinToPage,
    PinToStart,
    TortoiseGit,
    Favorite,
    Unfavorite,
    NewFolder,
    NewFile,
    NewFolderWithSelection,
    Refresh,
    Properties,
    More,
}

impl Act {
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::OpenWith => "Open with\u{2026}",
            Self::RunAsAdmin => "Run as administrator",
            Self::Compress => "Compress",
            Self::Extract => "Extract all",
            Self::AddToBookmarks => "Add to Bookmarks",
            Self::AddToTags => "Add to Tags",
            Self::Extensions => "Extensions",
            Self::Share => "Share",
            Self::Wallpaper => "Set as desktop background",
            Self::OpenNewTab => "Open in new tab",
            Self::OpenInOtherPane => "Open in other pane",
            Self::OpenContaining => "Open containing folder",
            Self::HideResult => "Hide from results",
            Self::CopyAllPaths => "Copy all paths",
            Self::ExportResults => "Export results\u{2026}",
            Self::Terminal => "Open in Terminal\u{2026}",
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
            Self::PinToPage => "Pin to page\u{2026}",
            Self::PinToStart => "Pin to Start",
            Self::TortoiseGit => "TortoiseGit\u{2026}",
            Self::Favorite => "Add to Favorites",
            Self::Unfavorite => "Remove from Favorites",
            Self::NewFolder => "New folder",
            Self::NewFile => "New text file",
            Self::NewFolderWithSelection => "New folder with selection",
            Self::Refresh => "Refresh",
            Self::Properties => "Properties",
            Self::More => "Show more options",
        }
    }

    fn keys(self) -> &'static str {
        match self {
            Self::Open => "Enter",
            Self::OpenInOtherPane => "Ctrl+Shift+O",
            Self::Terminal => "Ctrl+`",
            Self::Cut => "Ctrl+X",
            Self::Copy => "Ctrl+C",
            Self::Paste => "Ctrl+V",
            Self::Rename => "F2",
            Self::Delete | Self::DeletePermanent => "Del",
            Self::CopyPath => "Ctrl+Shift+C",
            Self::NewFolder => "Ctrl+Shift+N",
            Self::NewFolderWithSelection => "Ctrl+Alt+N",
            Self::Refresh => "F5",
            Self::Properties => "Alt+Enter",
            Self::More => "Shift+F10",
            Self::OpenNewTab
            | Self::OpenContaining
            | Self::HideResult
            | Self::CopyAllPaths
            | Self::ExportResults
            | Self::OpenWith
            | Self::RunAsAdmin
            | Self::CopyName
            | Self::Compress
            | Self::Extract
            | Self::AddToBookmarks
            | Self::AddToTags
            | Self::Extensions
            | Self::Share
            | Self::Wallpaper
            | Self::Pin
            | Self::Unpin
            | Self::PinToPage
            | Self::PinToStart
            | Self::TortoiseGit
            | Self::Favorite
            | Self::Unfavorite
            | Self::NewFile
            | Self::Restore
            | Self::EmptyRecycleBin => "",
        }
    }

    /// Segoe MDL2 Assets glyph.
    fn glyph(self) -> &'static str {
        match self {
            Self::Open => "\u{E8E5}",
            Self::OpenWith => "\u{E7AC}",
            Self::RunAsAdmin => "\u{E7EF}",
            Self::Compress => "\u{F012}",
            Self::Extract => "\u{F12B}",
            Self::AddToBookmarks => "\u{E728}",
            Self::AddToTags => "\u{E8EC}",
            Self::Extensions => "\u{EA86}",
            Self::Share => "\u{E72D}",
            Self::Wallpaper => "\u{E7F4}",
            Self::OpenNewTab | Self::OpenInOtherPane => "\u{E8A7}",
            Self::OpenContaining => "\u{E838}",
            Self::HideResult => "\u{ED1A}",
            Self::CopyAllPaths => "\u{E71B}",
            Self::ExportResults => "\u{EDE1}",
            Self::Terminal => "\u{E756}",
            Self::Cut => "\u{E8C6}",
            Self::Copy => "\u{E8C8}",
            Self::Paste => "\u{E77F}",
            Self::Rename => "\u{E8AC}",
            Self::Delete | Self::DeletePermanent | Self::EmptyRecycleBin => "\u{E74D}",
            Self::Restore => "\u{E777}",
            Self::CopyPath | Self::CopyName => "\u{E71B}",
            Self::Pin | Self::PinToPage | Self::PinToStart => "\u{E718}",
            Self::Unpin => "\u{E77A}",
            Self::TortoiseGit => "\u{E943}",
            Self::Favorite => "\u{E734}",
            Self::Unfavorite => "\u{E735}",
            Self::NewFolder | Self::NewFolderWithSelection => "\u{E8F4}",
            Self::NewFile => "\u{E8A5}",
            Self::Refresh => "\u{E72C}",
            Self::Properties => "\u{E946}",
            Self::More => "\u{E712}",
        }
    }

    /// True when hovering or pressing Right opens a cascaded submenu beside the item.
    pub const fn has_sub(self) -> bool {
        matches!(
            self,
            Self::Compress
                | Self::AddToBookmarks
                | Self::AddToTags
                | Self::Extensions
                | Self::Terminal
                | Self::TortoiseGit
        )
    }
}

/// `None` is a separator.
pub type Entry = Option<Act>;

pub fn is_executable_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "exe" | "bat" | "cmd" | "msi" | "ps1" | "com" | "scr"
    )
}

/// What the menu is opened on.
pub struct Context {
    pub items: usize,
    /// The single selected item is a .zip / an image / an executable.
    pub zip: bool,
    pub image: bool,
    pub executable: bool,
    pub folder: bool,
    pub pinned: bool,
    pub favorited: bool,
    pub can_paste: bool,
    pub background: bool,
    pub searching: bool,
    pub tag_view: bool,
    pub mtp: bool,
    pub shell_extensions: bool,
    pub quick_actions: bool,
    pub multi_side_pages: bool,
    pub can_pin_start: bool,
    pub has_tortoise: bool,
}

/// The entries for a context, separators included.
pub fn entries(c: &Context) -> Vec<Entry> {
    if c.mtp {
        return mtp_entries(c);
    }
    if c.searching {
        return search_entries(c);
    }
    let pin = if c.pinned { Act::Unpin } else { Act::Pin };
    let fav = if c.favorited {
        Act::Unfavorite
    } else {
        Act::Favorite
    };
    let mut v: Vec<Entry> = Vec::new();
    if c.background {
        if c.can_paste {
            v.push(Some(Act::Paste));
        }
        v.extend([
            Some(Act::NewFolder),
            Some(Act::NewFile),
            Some(Act::Refresh),
            None,
        ]);
        if c.quick_actions {
            v.extend([Some(Act::Terminal), Some(Act::CopyPath)]);
        }
        v.push(Some(pin));
        if c.multi_side_pages {
            v.push(Some(Act::PinToPage));
        }
        if c.can_pin_start {
            v.push(Some(Act::PinToStart));
        }
        v.push(Some(fav));
        if c.has_tortoise {
            v.push(Some(Act::TortoiseGit));
        }
        v.push(None);
    } else {
        v.push(Some(Act::Open));
        if c.tag_view && c.items == 1 {
            v.push(Some(Act::OpenContaining));
        }
        if c.items == 1 && !c.folder {
            if c.executable && c.quick_actions {
                v.push(Some(Act::RunAsAdmin));
            }
            v.push(Some(Act::OpenWith));
        }
        if c.folder && c.items == 1 {
            v.extend([Some(Act::OpenNewTab), Some(Act::OpenInOtherPane)]);
            if c.quick_actions {
                v.push(Some(Act::Terminal));
            }
        }
        v.extend([None, Some(Act::Cut), Some(Act::Copy)]);
        if c.items == 1 {
            v.push(Some(Act::Rename));
        }
        v.push(Some(Act::Delete));
        v.push(Some(Act::NewFolderWithSelection));
        if c.quick_actions {
            v.extend([None, Some(Act::CopyPath), Some(Act::CopyName)]);
        }
        if c.items == 1 {
            if c.folder {
                v.push(Some(pin));
                if c.multi_side_pages {
                    v.push(Some(Act::PinToPage));
                }
            }
            if c.can_pin_start {
                v.push(Some(Act::PinToStart));
            }
            v.push(Some(fav));
        }
        v.push(None);
        if c.zip {
            v.push(Some(Act::Extract));
        }
        v.push(Some(Act::Compress));
        v.push(Some(Act::Share));
        v.push(None);
        v.push(Some(Act::AddToBookmarks));
        v.push(Some(Act::AddToTags));
        v.push(Some(Act::Extensions));
        if c.has_tortoise {
            v.push(Some(Act::TortoiseGit));
        }
        if c.image && c.quick_actions {
            v.push(Some(Act::Wallpaper));
        }
        v.push(None);
    }
    v.push(Some(Act::Properties));
    if c.shell_extensions {
        v.push(Some(Act::More));
    }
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

#[path = "ctxmenu_paint.rs"]
mod paint_mod;
pub use paint_mod::{hit, mtp_entries, paint_panel, place, rows, search_entries, size, step};
#[cfg(test)]
use paint_mod::{PAD_DIP, ROW_DIP, SEP_DIP, WIDTH_DIP};

#[cfg(test)]
#[path = "ctxmenu_tests.rs"]
mod tests;
