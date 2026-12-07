//! Settings card definitions for Preview, Search & System, Launcher, and About tabs.

use std::borrow::Cow;

use super::settings_specs::{CardSpec, RowSpec};
use super::{Choice, ControlKind, SettingsContext};
use crate::display::{Display, SidebarSectionId, TextSize};

fn sidebar_label(id: SidebarSectionId) -> &'static str {
    match id {
        SidebarSectionId::Pinned => "Pinned",
        SidebarSectionId::Drives => "Drives",
        SidebarSectionId::RecycleBin => "Recycle Bin",
        SidebarSectionId::Network => "Network",
        SidebarSectionId::Linux => "Linux (WSL)",
        SidebarSectionId::Tags => "Tags",
    }
}

pub(super) fn preview_specs(d: &Display) -> Vec<CardSpec> {
    vec![
        CardSpec {
            title: "Quick Preview & Pane",
            rows: vec![
                RowSpec::simple(
                    "Quick Preview with Space",
                    "Press Space on an item to open floating preview",
                    ControlKind::Toggle {
                        on: d.quick_preview_space,
                        choice: Choice::QuickPreviewSpace(!d.quick_preview_space),
                    },
                ),
                RowSpec::simple(
                    "Auto-open Preview Pane",
                    "Open side preview automatically when selecting one file",
                    ControlKind::Toggle {
                        on: d.auto_preview_pane,
                        choice: Choice::AutoPreviewPane(!d.auto_preview_pane),
                    },
                ),
                RowSpec::simple(
                    "Office preview handlers",
                    "Use installed out-of-process Word/Excel/PowerPoint handlers",
                    ControlKind::Toggle {
                        on: d.office_preview_handler,
                        choice: Choice::OfficePreviewHandler(!d.office_preview_handler),
                    },
                ),
                RowSpec::simple(
                    "Internet PDF thumbnails",
                    "Allow thumbnails/previews for PDFs marked ZoneId >= 3 (MotW)",
                    ControlKind::Toggle {
                        on: d.pdf_internet_thumbs,
                        choice: Choice::PdfInternetThumbs(!d.pdf_internet_thumbs),
                    },
                ),
            ],
        },
        CardSpec {
            title: "Text, Code & Media",
            rows: vec![
                RowSpec::simple(
                    "Code & text font size",
                    "Text size inside Preview Pane and Quick Preview",
                    ControlKind::Segmented(&[
                        (Choice::PreviewTextSize(TextSize::Small), "Small"),
                        (Choice::PreviewTextSize(TextSize::Medium), "Medium"),
                        (Choice::PreviewTextSize(TextSize::Large), "Large"),
                    ]),
                ),
                RowSpec::simple(
                    "Pretty print JSON & XML",
                    "Format minified JSON/XML cleanly when previewing",
                    ControlKind::Toggle {
                        on: d.preview_pretty,
                        choice: Choice::PreviewPretty(!d.preview_pretty),
                    },
                ),
                RowSpec::simple(
                    "Rich Markdown preview",
                    "Render Markdown headings, lists and code blocks cleanly",
                    ControlKind::Toggle {
                        on: d.preview_markdown,
                        choice: Choice::PreviewMarkdown(!d.preview_markdown),
                    },
                ),
                RowSpec::simple(
                    "Mute video preview",
                    "Start video previews muted by default",
                    ControlKind::Toggle {
                        on: d.preview_mute_video,
                        choice: Choice::PreviewMuteVideo(!d.preview_mute_video),
                    },
                ),
            ],
        },
    ]
}

pub(super) fn system_specs(d: &Display, ctx: &SettingsContext) -> Vec<CardSpec> {
    let mut sidebar_rows = Vec::new();
    for (idx, &id) in d.sidebar_order.iter().enumerate() {
        let on = d.sidebar_shown(id);
        let hint = if id == SidebarSectionId::Linux && !d.wsl_available {
            "Requires WSL (wsl.exe not detected)"
        } else {
            "Toggle visibility or move up"
        };
        sidebar_rows.push(RowSpec::simple(
            sidebar_label(id),
            hint,
            ControlKind::ReorderToggle {
                on,
                toggle: Choice::SidebarToggle(id),
                up: Choice::SidebarMoveUp(id),
                can_up: idx > 0,
            },
        ));
    }

    let index_status = if ctx.index_battery_paused {
        crate::i18n::ts("Paused automatically while Battery Saver is active").to_owned()
    } else if ctx.index_building {
        crate::i18n::ts("Updating NTFS index in background\u{2026}").to_owned()
    } else if d.search_index {
        if crate::i18n::vi() {
            format!(
                "{} mục sẵn sàng (ẩn thư mục không có quyền mở)",
                ctx.index_count
            )
        } else {
            format!(
                "{} entries ready (hides inaccessible folders)",
                ctx.index_count
            )
        }
    } else {
        crate::i18n::ts("NTFS index (off by default)").to_owned()
    };

    let mut index_rows = vec![
        RowSpec {
            label: Cow::Borrowed("Search index"),
            hint: Cow::Owned(index_status),
            label_raw: false,
            hint_raw: true,
            control: ControlKind::Toggle {
                on: d.search_index,
                choice: Choice::SearchIndex(!d.search_index),
            },
        },
        RowSpec::simple(
            "Index system & cache folders",
            "Include Windows\\WinSxS, Temp and AppData caches",
            ControlKind::Toggle {
                on: d.index_system_folders,
                choice: Choice::IndexSystemFolders(!d.index_system_folders),
            },
        ),
        RowSpec::simple(
            "Pause indexing",
            "Temporarily halt index updates (keeps current data)",
            ControlKind::Toggle {
                on: d.index_paused,
                choice: Choice::IndexPaused(!d.index_paused),
            },
        ),
        RowSpec::simple(
            "Rebuild index",
            "Rescan all fixed NTFS drives now",
            ControlKind::Button {
                choice: Choice::RebuildIndex,
                label: "Rebuild",
            },
        ),
        RowSpec::simple(
            "Clear index & turn off",
            "Delete saved index database and disable indexing",
            ControlKind::Button {
                choice: Choice::ClearIndexOff,
                label: "Clear",
            },
        ),
        RowSpec::simple(
            "Exclude folder from index",
            "Pick a folder to omit from search index results",
            ControlKind::Button {
                choice: Choice::ExcludeFolder,
                label: "Browse",
            },
        ),
        RowSpec::simple(
            "Reset exclusions & rebuild",
            "Remove all custom folder exclusions and rebuild",
            ControlKind::Button {
                choice: Choice::ResetExcludesRebuild,
                label: "Reset",
            },
        ),
    ];
    for (i, folder) in ctx.index_excludes.iter().enumerate() {
        index_rows.push(RowSpec {
            label: Cow::Owned(folder.clone()),
            hint: Cow::Borrowed("Excluded from search index"),
            label_raw: true,
            hint_raw: false,
            control: ControlKind::Button {
                choice: Choice::ReincludeFolder(i),
                label: "Add back",
            },
        });
    }

    vec![
        CardSpec {
            title: "Windows Integration",
            rows: vec![
                RowSpec::simple(
                    "Default file manager",
                    "Open folders, drives and Win+E in Luna (HKCU only)",
                    ControlKind::Segmented(&[
                        (Choice::DefaultFm(false), "Off"),
                        (Choice::DefaultFm(true), "On"),
                        (Choice::RestoreExplorer, "Restore"),
                    ]),
                ),
                RowSpec::simple(
                    "Intercept 'Show in folder'",
                    "Handle Explorer explore verb via HKCU when Default FM is ON",
                    ControlKind::Toggle {
                        on: d.intercept_show_in_folder,
                        choice: Choice::InterceptShowInFolder(!d.intercept_show_in_folder),
                    },
                ),
            ],
        },
        CardSpec {
            title: "Sidebar Organization",
            rows: sidebar_rows,
        },
        CardSpec {
            title: "Search Index",
            rows: index_rows,
        },
        CardSpec {
            title: "History & Suggestions",
            rows: vec![
                RowSpec::simple(
                    "Remember path & search history",
                    "Off stops saving new items and clears dropdown suggestions",
                    ControlKind::Toggle {
                        on: d.remember_history,
                        choice: Choice::RememberHistory(!d.remember_history),
                    },
                ),
                RowSpec::simple(
                    "Typed path history",
                    "Clear saved addresses from address bar suggestions",
                    ControlKind::Button {
                        choice: Choice::ClearTypedHistory,
                        label: "Clear",
                    },
                ),
                RowSpec::simple(
                    "Search query history",
                    "Clear saved keywords from search suggestions",
                    ControlKind::Button {
                        choice: Choice::ClearSearchHistory,
                        label: "Clear",
                    },
                ),
            ],
        },
    ]
}

pub(super) fn launcher_specs(d: &Display, ctx: &SettingsContext) -> Vec<CardSpec> {
    let hotkey_hint = ctx
        .hotkey_msg
        .clone()
        .or_else(|| {
            luna_core::hotkey::HotkeySpec::parse(&ctx.launcher_hotkey)
                .ok()
                .and_then(|s| s.warning())
                .map(|w| crate::i18n::ts(w).to_owned())
        })
        .unwrap_or_else(|| {
            crate::i18n::ts("Requires Ctrl, Alt or Win + key (Backspace clears)").to_owned()
        });
    vec![CardSpec {
        title: "Quick Launcher",
        rows: vec![
            RowSpec::simple(
                "Start with Windows",
                "Run lightweight background helper at sign-in",
                ControlKind::Toggle {
                    on: d.autostart,
                    choice: Choice::Autostart(!d.autostart),
                },
            ),
            RowSpec::simple(
                "Global launcher hotkey",
                "Allow hotkey from any app (off = Ctrl+K inside Luna only)",
                ControlKind::Toggle {
                    on: d.launcher_global_hotkey,
                    choice: Choice::LauncherGlobal(!d.launcher_global_hotkey),
                },
            ),
            RowSpec {
                label: Cow::Borrowed("Launcher shortcut"),
                hint: Cow::Owned(hotkey_hint),
                label_raw: false,
                hint_raw: true,
                control: ControlKind::HotkeyBox {
                    text: ctx.launcher_hotkey.clone(),
                    recording: ctx.recording_hotkey,
                    reset: Choice::ResetHotkey,
                },
            },
        ],
    }]
}

pub(super) fn app_specs() -> Vec<CardSpec> {
    vec![CardSpec {
        title: "Luna Explorer",
        rows: vec![
            RowSpec::simple(
                "Installation",
                "Start menu, uninstall from Windows Settings",
                ControlKind::Button {
                    choice: Choice::Install,
                    label: "Install",
                },
            ),
            RowSpec::simple(
                "Updates",
                "Check GitHub releases for new versions",
                ControlKind::Button {
                    choice: Choice::Updates,
                    label: "Updates",
                },
            ),
        ],
    }]
}
