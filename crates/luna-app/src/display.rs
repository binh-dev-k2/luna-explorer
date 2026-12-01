//! Display preferences shared by every pane: hidden files, extensions, thumbnails, theme,
//! the default view and the UI language. Read during painting, so they live in a UI-thread cell like the palette.

use std::cell::Cell;

use crate::i18n::{self, Lang};
use crate::layout::View;
use luna_core::settings::Settings;
use luna_ui::palette::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Display {
    pub hidden: bool,
    pub extensions: bool,
    pub thumbnails: bool,
    pub theme: Mode,
    pub view: View,
    pub lang: Lang,
    pub sidebar_collapsed: bool,
    /// Live system state (registry/disk), shown in Settings but not stored in the file.
    pub default_fm: bool,
    pub installed: bool,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            hidden: false,
            extensions: true,
            thumbnails: true,
            theme: Mode::System,
            view: View::Details,
            lang: Lang::English,
            sidebar_collapsed: false,
            default_fm: false,
            installed: false,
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
            theme: match s.get("theme") {
                Some("light") => Mode::Light,
                Some("dark") => Mode::Dark,
                _ => Mode::System,
            },
            view: match s.get("view") {
                Some("grid") => View::Grid,
                _ => View::Details,
            },
            lang: match s.get("language") {
                Some("vi") => Lang::Vietnamese,
                Some("en") => Lang::English,
                _ => i18n::system_lang(),
            },
            sidebar_collapsed: flag(s, "sidebar_collapsed", d.sidebar_collapsed),
            default_fm: false,
            installed: false,
        }
    }

    pub fn store(&self, s: &mut Settings) {
        s.set("hidden", bit(self.hidden));
        s.set("extensions", bit(self.extensions));
        s.set("thumbnails", bit(self.thumbnails));
        s.set("sidebar_collapsed", bit(self.sidebar_collapsed));
        let theme = match self.theme {
            Mode::System => "system",
            Mode::Light => "light",
            Mode::Dark => "dark",
        };
        s.set("theme", theme);
        let view = match self.view {
            View::Details => "details",
            View::Grid => "grid",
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
            theme: Mode::Dark,
            view: View::Grid,
            lang: Lang::Vietnamese,
            sidebar_collapsed: true,
            default_fm: false,
            installed: false,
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
}
