//! Grouped Settings card specs: Appearance & Files tabs (other tabs live in `settings_specs_extra.rs`).

use std::borrow::Cow;

use super::{Choice, ControlKind, SettingsContext, SettingsTab};
use crate::display::{Density, Display, StartupMode};
use crate::i18n::Lang;
use crate::layout::View;
use luna_ui::palette::Mode;

pub(super) struct RowSpec {
    pub label: Cow<'static, str>,
    pub hint: Cow<'static, str>,
    pub label_raw: bool,
    pub hint_raw: bool,
    pub control: ControlKind,
}

impl RowSpec {
    pub fn simple(label: &'static str, hint: &'static str, control: ControlKind) -> Self {
        Self {
            label: Cow::Borrowed(label),
            hint: Cow::Borrowed(hint),
            label_raw: false,
            hint_raw: false,
            control,
        }
    }
}

pub(super) struct CardSpec {
    pub title: &'static str,
    pub rows: Vec<RowSpec>,
}

pub(super) fn specs(tab: SettingsTab, d: &Display, ctx: &SettingsContext) -> Vec<CardSpec> {
    match tab {
        SettingsTab::Appearance => appearance_specs(d),
        SettingsTab::Files => files_specs(d, ctx),
        SettingsTab::Preview => super::settings_specs_extra::preview_specs(d),
        SettingsTab::System => super::settings_specs_extra::system_specs(d, ctx),
        SettingsTab::Launcher => super::settings_specs_app::launcher_specs(d, ctx),
        SettingsTab::Benchmark => super::settings_specs_app::benchmark_specs(ctx),
        SettingsTab::App => super::settings_specs_app::app_specs(ctx),
    }
}

fn appearance_specs(d: &Display) -> Vec<CardSpec> {
    vec![
        CardSpec {
            title: "Theme & Language",
            rows: vec![
                RowSpec::simple(
                    "Theme",
                    "System follows the Windows setting",
                    ControlKind::Segmented(&[
                        (Choice::Theme(Mode::System), "System"),
                        (Choice::Theme(Mode::Light), "Light"),
                        (Choice::Theme(Mode::Dark), "Dark"),
                    ]),
                ),
                RowSpec::simple(
                    "Language",
                    "Menus, labels and messages",
                    ControlKind::Segmented(&[
                        (Choice::Language(Lang::English), "English"),
                        (Choice::Language(Lang::Vietnamese), "Tiếng Việt"),
                    ]),
                ),
                RowSpec::simple(
                    "Density",
                    "Row height, sidebar and toolbar spacing",
                    ControlKind::Segmented(&[
                        (Choice::Density(Density::Compact), "Compact"),
                        (Choice::Density(Density::Normal), "Normal"),
                        (Choice::Density(Density::Spacious), "Spacious"),
                    ]),
                ),
            ],
        },
        CardSpec {
            title: "Effects & Motion",
            rows: vec![
                RowSpec::simple(
                    "Visual effects",
                    "Mica translucency, shadows, borders and row tinting",
                    ControlKind::Toggle {
                        on: d.visual_effects,
                        choice: Choice::VisualEffects(!d.visual_effects),
                    },
                ),
                RowSpec::simple(
                    "Smooth scrolling",
                    "Animate wheel scrolling smoothly",
                    ControlKind::Toggle {
                        on: d.smooth_scroll,
                        choice: Choice::SmoothScroll(!d.smooth_scroll),
                    },
                ),
                RowSpec::simple(
                    "Reduce motion",
                    "Turn off UI transitions and spring effects",
                    ControlKind::Toggle {
                        on: d.reduce_motion,
                        choice: Choice::ReduceMotion(!d.reduce_motion),
                    },
                ),
            ],
        },
        CardSpec {
            title: "Startup & Layout",
            rows: vec![
                RowSpec::simple(
                    "When Luna starts",
                    "Ignored when opening a specific folder from shell or CLI",
                    ControlKind::Segmented(&[
                        (Choice::StartupMode(StartupMode::Home), "Home"),
                        (Choice::StartupMode(StartupMode::LastFolder), "Last"),
                        (Choice::StartupMode(StartupMode::RestoreTabs), "Tabs"),
                    ]),
                ),
                RowSpec::simple(
                    "Address bar position",
                    "Place toolbar and address bar at top or bottom",
                    ControlKind::Segmented(&[
                        (Choice::ToolbarBottom(false), "Top"),
                        (Choice::ToolbarBottom(true), "Bottom"),
                    ]),
                ),
                RowSpec::simple(
                    "Recent items on Home",
                    "Show recently used files and folders on Home page",
                    ControlKind::Toggle {
                        on: d.show_home_recent,
                        choice: Choice::ShowHomeRecent(!d.show_home_recent),
                    },
                ),
                RowSpec::simple(
                    "Tags in sidebar",
                    "Show color tag filters in the navigation sidebar",
                    ControlKind::Toggle {
                        on: d.show_sidebar_tags,
                        choice: Choice::ShowSidebarTags(!d.show_sidebar_tags),
                    },
                ),
            ],
        },
    ]
}

fn files_specs(d: &Display, ctx: &SettingsContext) -> Vec<CardSpec> {
    let thumb_usage = if ctx.thumb_cache_bytes == 0 {
        crate::i18n::ts("On-disk cache is empty").to_owned()
    } else if crate::i18n::vi() {
        format!(
            "Đang dùng {} trên đĩa",
            luna_core::format::bytes(ctx.thumb_cache_bytes)
        )
    } else {
        format!(
            "Using {} on disk",
            luna_core::format::bytes(ctx.thumb_cache_bytes)
        )
    };
    vec![
        CardSpec {
            title: "Layout & Folder Memory",
            rows: vec![
                RowSpec::simple(
                    "Default view",
                    "Used for new tabs and windows",
                    ControlKind::Segmented(&[
                        (Choice::View(View::Details), "Details"),
                        (Choice::View(View::Grid), "Grid"),
                        (Choice::View(View::Columns), "Columns"),
                    ]),
                ),
                RowSpec::simple(
                    "Sort & group mode",
                    "Share one rule globally or remember per folder",
                    ControlKind::Segmented(&[
                        (Choice::PerFolderSort(false), "Global"),
                        (Choice::PerFolderSort(true), "Per folder"),
                    ]),
                ),
                RowSpec::simple(
                    "Remember view per folder",
                    "Keep Details, Grid or Columns mode separately per folder",
                    ControlKind::Toggle {
                        on: d.per_folder_view,
                        choice: Choice::PerFolderView(!d.per_folder_view),
                    },
                ),
                RowSpec::simple(
                    "Columns",
                    "Right-click the column header to pick columns",
                    ControlKind::Button {
                        choice: Choice::ResetColumns,
                        label: "Reset",
                    },
                ),
            ],
        },
        CardSpec {
            title: "Visibility & Status",
            rows: vec![
                RowSpec::simple(
                    "Hidden files",
                    "Also Ctrl+H",
                    ControlKind::Toggle {
                        on: d.hidden,
                        choice: Choice::Hidden(!d.hidden),
                    },
                ),
                RowSpec::simple(
                    "File extensions",
                    "Show .txt, .jpg\u{2026} after names",
                    ControlKind::Toggle {
                        on: d.extensions,
                        choice: Choice::Extensions(!d.extensions),
                    },
                ),
                RowSpec::simple(
                    "Cloud sync badges",
                    "Show OneDrive/cloud status badges from file attributes",
                    ControlKind::Toggle {
                        on: d.cloud_status,
                        choice: Choice::CloudStatus(!d.cloud_status),
                    },
                ),
                RowSpec::simple(
                    "Auto-compute folder sizes",
                    "Calculate subfolder sizes in background for Details view",
                    ControlKind::Toggle {
                        on: d.dir_sizes,
                        choice: Choice::DirSizes(!d.dir_sizes),
                    },
                ),
                RowSpec::simple(
                    "Saved folder sizes",
                    "Remove cached subfolder sizes from disk and memory",
                    ControlKind::Button {
                        choice: Choice::ClearDirSizes,
                        label: "Clear",
                    },
                ),
            ],
        },
        CardSpec {
            title: "Thumbnails & Cache",
            rows: vec![
                RowSpec::simple(
                    "Thumbnails",
                    "Photo and video previews in grid view",
                    ControlKind::Toggle {
                        on: d.thumbnails,
                        choice: Choice::Thumbnails(!d.thumbnails),
                    },
                ),
                RowSpec::simple(
                    "Save thumbnails to disk",
                    "Speed up revisiting media folders (LRU eviction)",
                    ControlKind::Toggle {
                        on: d.thumb_disk_cache,
                        choice: Choice::ThumbDiskCache(!d.thumb_disk_cache),
                    },
                ),
                RowSpec::simple(
                    "Thumbnail cache limit",
                    "Oldest cached thumbnails are removed past this size",
                    ControlKind::Segmented(&[
                        (Choice::ThumbCacheLimit(512), "512 MB"),
                        (Choice::ThumbCacheLimit(1024), "1 GB"),
                        (Choice::ThumbCacheLimit(2048), "2 GB"),
                        (Choice::ThumbCacheLimit(5120), "5 GB"),
                    ]),
                ),
                RowSpec {
                    label: Cow::Borrowed("Clear thumbnail cache"),
                    hint: Cow::Owned(thumb_usage),
                    label_raw: false,
                    hint_raw: true,
                    control: ControlKind::Button {
                        choice: Choice::ClearThumbCache,
                        label: "Clear",
                    },
                },
            ],
        },
        CardSpec {
            title: "Files, Context Menu & Deletion",
            rows: vec![
                RowSpec::simple(
                    "Browse ZIP in Luna",
                    "Off opens .zip archives with the default Windows app",
                    ControlKind::Toggle {
                        on: d.browse_zip,
                        choice: Choice::BrowseZip(!d.browse_zip),
                    },
                ),
                RowSpec::simple(
                    "Third-party menu items",
                    "Show 'Show more options' and shell extensions in right-click",
                    ControlKind::Toggle {
                        on: d.shell_extensions,
                        choice: Choice::ShellExtensions(!d.shell_extensions),
                    },
                ),
                RowSpec::simple(
                    "Quick actions in menu",
                    "Show Copy path, Open in Terminal and Run as admin",
                    ControlKind::Toggle {
                        on: d.menu_quick_actions,
                        choice: Choice::MenuQuickActions(!d.menu_quick_actions),
                    },
                ),
                RowSpec::simple(
                    "Confirm before moving to Recycle Bin",
                    "Ask on Delete; Shift+Delete always asks",
                    ControlKind::Toggle {
                        on: d.confirm_recycle,
                        choice: Choice::ConfirmRecycle(!d.confirm_recycle),
                    },
                ),
            ],
        },
    ]
}
