//! Display & behavior preferences shared by every pane and persisted in `settings.ini`.
//! Stored in a UI-thread `Cell` for fast zero-allocation reads during painting.

#[path = "display_prefs.rs"]
mod prefs_io;

use std::cell::Cell;

use crate::i18n::Lang;
use crate::layout::View;
use luna_core::settings::Settings;
use luna_ui::palette::Mode;

/// UI spacing density for lists, sidebar, and toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Density {
    Compact,
    #[default]
    Normal,
    Spacious,
}

/// Startup page/session behavior when launching Luna without a target folder argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StartupMode {
    #[default]
    Home,
    LastFolder,
    RestoreTabs,
}

/// Text/code font size in the preview pane and Quick Preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextSize {
    Small,
    #[default]
    Medium,
    Large,
}

/// Sidebar sections whose visibility and display order can be customized.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum SidebarSectionId {
    #[default]
    Pinned = 0,
    Drives = 1,
    RecycleBin = 2,
    Network = 3,
    Linux = 4,
    Tags = 5,
}

pub const DEFAULT_SIDEBAR_ORDER: [SidebarSectionId; 6] = [
    SidebarSectionId::Pinned,
    SidebarSectionId::Drives,
    SidebarSectionId::RecycleBin,
    SidebarSectionId::Network,
    SidebarSectionId::Linux,
    SidebarSectionId::Tags,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Display {
    // Group A
    pub startup_mode: StartupMode,
    // Group B
    pub per_folder_sort: bool,
    pub per_folder_view: bool,
    // Group C
    pub hidden: bool,
    pub extensions: bool,
    pub thumbnails: bool,
    pub confirm_recycle: bool,
    pub theme: Mode,
    pub density: Density,
    pub visual_effects: bool,
    pub smooth_scroll: bool,
    pub reduce_motion: bool,
    pub view: View,
    pub lang: Lang,
    pub sidebar_collapsed: bool,
    pub sidebar_sections_collapsed: u8,
    pub thumb_size: u16,
    pub show_home_recent: bool,
    pub show_sidebar_tags: bool,
    pub dir_sizes: bool,
    pub thumb_disk_cache: bool,
    pub thumb_cache_limit_mb: u16,
    pub cloud_status: bool,
    // Group D
    pub toolbar_bottom: bool,
    pub sidebar_order: [SidebarSectionId; 6],
    pub sidebar_hidden_mask: u8,
    pub intercept_show_in_folder: bool,
    // Group E
    pub browse_zip: bool,
    pub shell_extensions: bool,
    pub menu_quick_actions: bool,
    pub pdf_internet_thumbs: bool,
    // Group F
    pub quick_preview_space: bool,
    pub auto_preview_pane: bool,
    pub office_preview_handler: bool,
    pub preview_text_size: TextSize,
    pub preview_pretty: bool,
    pub preview_markdown: bool,
    pub preview_mute_video: bool,
    // Group G
    pub search_index: bool,
    pub index_system_folders: bool,
    pub index_paused: bool,
    pub remember_history: bool,
    pub git_status: bool,
    pub split_ratio_pct: u8,
    // Group H
    pub launcher_global_hotkey: bool,
    // Live system state (not stored directly as booleans in Display).
    pub default_fm: bool,
    pub installed: bool,
    pub autostart: bool,
    pub wsl_available: bool,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            startup_mode: StartupMode::Home,
            per_folder_sort: false,
            per_folder_view: false,
            hidden: false,
            extensions: true,
            thumbnails: true,
            confirm_recycle: false,
            theme: Mode::System,
            density: Density::Normal,
            visual_effects: true,
            smooth_scroll: true,
            reduce_motion: false,
            view: View::Details,
            lang: Lang::English,
            sidebar_collapsed: false,
            sidebar_sections_collapsed: 0,
            thumb_size: crate::grid::DEFAULT_THUMB_DIP,
            show_home_recent: true,
            show_sidebar_tags: true,
            dir_sizes: true,
            thumb_disk_cache: true,
            thumb_cache_limit_mb: 1024,
            cloud_status: true,
            toolbar_bottom: false,
            sidebar_order: DEFAULT_SIDEBAR_ORDER,
            sidebar_hidden_mask: 0,
            intercept_show_in_folder: false,
            browse_zip: true,
            shell_extensions: true,
            menu_quick_actions: true,
            pdf_internet_thumbs: false,
            quick_preview_space: true,
            auto_preview_pane: false,
            office_preview_handler: true,
            preview_text_size: TextSize::Medium,
            preview_pretty: true,
            preview_markdown: true,
            preview_mute_video: true,
            search_index: false,
            index_system_folders: false,
            index_paused: false,
            remember_history: true,
            git_status: true,
            split_ratio_pct: 50,
            launcher_global_hotkey: true,
            default_fm: false,
            installed: false,
            autostart: false,
            wsl_available: false,
        }
    }
}

impl Display {
    pub fn load(s: &Settings) -> Self {
        prefs_io::load(s)
    }

    pub fn store(&self, s: &mut Settings) {
        prefs_io::store(self, s);
    }

    /// Returns whether `id` is currently enabled in the sidebar.
    pub fn sidebar_shown(&self, id: SidebarSectionId) -> bool {
        let bit = 1u8 << (id as u8);
        if id == SidebarSectionId::Tags {
            self.show_sidebar_tags && (self.sidebar_hidden_mask & bit) == 0
        } else {
            (self.sidebar_hidden_mask & bit) == 0
        }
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
