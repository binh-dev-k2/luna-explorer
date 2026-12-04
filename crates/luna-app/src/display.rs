//! Display preferences shared by every pane: hidden files, extensions, thumbnails, theme,
//! the default view and the UI language. Read during painting, so they live in a UI-thread cell like the palette.

use std::cell::Cell;

use crate::i18n::{self, Lang};
use crate::layout::View;
use luna_core::settings::Settings;
use luna_ui::palette::Mode;

/// UI spacing density for lists, sidebar, and toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Density {
    #[default]
    Normal,
    Compact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Display {
    pub hidden: bool,
    pub extensions: bool,
    pub thumbnails: bool,
    pub confirm_recycle: bool,
    pub theme: Mode,
    pub density: Density,
    pub visual_effects: bool,
    pub smooth_animations: bool,
    pub view: View,
    pub lang: Lang,
    pub sidebar_collapsed: bool,
    pub sidebar_sections_collapsed: u8,
    pub thumb_size: u16,
    pub search_index: bool,
    /// Live system state (registry/disk), shown in Settings but not stored in the file.
    pub default_fm: bool,
    pub installed: bool,
    pub autostart: bool,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            hidden: false,
            extensions: true,
            thumbnails: true,
            confirm_recycle: false,
            theme: Mode::System,
            density: Density::Normal,
            visual_effects: true,
            smooth_animations: true,
            view: View::Details,
            lang: Lang::English,
            sidebar_collapsed: false,
            sidebar_sections_collapsed: 0,
            thumb_size: crate::grid::DEFAULT_THUMB_DIP,
            search_index: false,
            default_fm: false,
            installed: false,
            autostart: false,
        }
    }
}

fn flag(s: &Settings, key: &str, default: bool) -> bool {
    match s.get(key) {
        Some("1") => true,
        Some("0") => false,
        _ => default,
    }
}

fn bit(b: bool) -> &'static str {
    if b {
        "1"
    } else {
        "0"
    }
}

impl Display {
    pub fn load(s: &Settings) -> Self {
        let d = Self::default();
        Self {
            hidden: flag(s, "hidden", d.hidden),
            extensions: flag(s, "extensions", d.extensions),
            thumbnails: flag(s, "thumbnails", d.thumbnails),
            confirm_recycle: flag(s, "confirm_recycle", d.confirm_recycle),
            theme: match s.get("theme") {
                Some("light") => Mode::Light,
                Some("dark") => Mode::Dark,
                _ => Mode::System,
            },
            density: match s.get("density") {
                Some("compact") => Density::Compact,
                _ => Density::Normal,
            },
            visual_effects: flag(s, "visual_effects", d.visual_effects),
            smooth_animations: flag(s, "smooth_animations", d.smooth_animations),
            view: match s.get("view") {
                Some("grid") => View::Grid,
                Some("columns") => View::Columns,
                _ => View::Details,
            },
            lang: match s.get("language") {
                Some("vi") => Lang::Vietnamese,
                Some("en") => Lang::English,
                _ => i18n::system_lang(),
            },
            sidebar_collapsed: flag(s, "sidebar_collapsed", d.sidebar_collapsed),
            sidebar_sections_collapsed: s
                .get("sidebar_sections_collapsed")
                .and_then(|v| v.parse::<u8>().ok())
                .map_or(d.sidebar_sections_collapsed, |v| v & 0x07),
            thumb_size: s
                .get("thumb_size")
                .and_then(|v| v.parse::<u16>().ok())
                .map_or(d.thumb_size, |v| {
                    v.clamp(crate::grid::MIN_THUMB_DIP, crate::grid::MAX_THUMB_DIP)
                }),
            search_index: flag(s, "search_index", d.search_index),
            default_fm: false,
            installed: false,
            autostart: false,
        }
    }

    pub fn store(&self, s: &mut Settings) {
        s.set("hidden", bit(self.hidden));
        s.set("extensions", bit(self.extensions));
        s.set("thumbnails", bit(self.thumbnails));
        s.set("confirm_recycle", bit(self.confirm_recycle));
        s.set("sidebar_collapsed", bit(self.sidebar_collapsed));
        s.set(
            "sidebar_sections_collapsed",
            &self.sidebar_sections_collapsed.to_string(),
        );
        s.set("thumb_size", &self.thumb_size.to_string());
        s.set("search_index", bit(self.search_index));
        s.set("visual_effects", bit(self.visual_effects));
        s.set("smooth_animations", bit(self.smooth_animations));
        let theme = match self.theme {
            Mode::System => "system",
            Mode::Light => "light",
            Mode::Dark => "dark",
        };
        s.set("theme", theme);
        let density = match self.density {
            Density::Normal => "normal",
            Density::Compact => "compact",
        };
        s.set("density", density);
        let view = match self.view {
            View::Details => "details",
            View::Grid => "grid",
            View::Columns => "columns",
        };
        s.set("view", view);
        let lang = match self.lang {
            Lang::English => "en",
            Lang::Vietnamese => "vi",
        };
        s.set("language", lang);
    }
}

thread_local! {
    static CURRENT: Cell<Display> = Cell::new(Display::default());
}

pub fn opts() -> Display {
    CURRENT.with(Cell::get)
}

pub fn set(d: Display) {
    CURRENT.with(|c| c.set(d));
}

/// Confirmation prompt required before deleting the current selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteConfirm {
    None,
    Recycle,
    Permanent,
}

/// Decides whether deleting regular files asks first based on `confirm_recycle` and `Shift`.
pub const fn delete_confirm_kind(confirm_recycle: bool, shift: bool) -> DeleteConfirm {
    if shift {
        DeleteConfirm::Permanent
    } else if confirm_recycle {
        DeleteConfirm::Recycle
    } else {
        DeleteConfirm::None
    }
}

/// Name as shown in the list: without the extension when extensions are hidden.
pub fn shown_name(name: &str, is_dir: bool) -> &str {
    if is_dir || opts().extensions {
        return name;
    }
    match name.rfind('.') {
        Some(0) | None => name,
        Some(i) => &name[..i],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_defaults() {
        let d = Display {
            hidden: true,
            extensions: false,
            thumbnails: false,
            confirm_recycle: true,
            theme: Mode::Dark,
            density: Density::Compact,
            visual_effects: false,
            smooth_animations: false,
            view: View::Columns,
            lang: Lang::Vietnamese,
            sidebar_collapsed: true,
            sidebar_sections_collapsed: 5,
            thumb_size: 200,
            search_index: true,
            default_fm: false,
            installed: false,
            autostart: false,
        };
        let mut s = Settings::default();
        d.store(&mut s);
        assert_eq!(Display::load(&s), d);
        let fresh = Display::load(&Settings::default());
        assert_eq!(
            fresh.lang,
            i18n::system_lang(),
            "language follows Windows by default"
        );
        assert_eq!(
            Display {
                lang: Lang::English,
                ..fresh
            },
            Display::default()
        );
    }

    #[test]
    fn hides_extensions_only_for_files() {
        set(Display {
            extensions: false,
            ..Display::default()
        });
        assert_eq!(shown_name("report.final.txt", false), "report.final");
        assert_eq!(shown_name(".gitignore", false), ".gitignore");
        assert_eq!(shown_name("my.folder", true), "my.folder");
        set(Display::default());
        assert_eq!(shown_name("a.txt", false), "a.txt");
    }

    #[test]
    fn delete_confirm_respects_flag_and_shift() {
        assert_eq!(delete_confirm_kind(false, false), DeleteConfirm::None);
        assert_eq!(delete_confirm_kind(true, false), DeleteConfirm::Recycle);
        assert_eq!(delete_confirm_kind(false, true), DeleteConfirm::Permanent);
        assert_eq!(delete_confirm_kind(true, true), DeleteConfirm::Permanent);
    }
}
