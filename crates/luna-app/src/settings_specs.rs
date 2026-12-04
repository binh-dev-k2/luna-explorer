//! Grouped Settings card definitions for each category tab.

use super::{Choice, ControlKind, SettingsTab};
use crate::display::{Density, Display};
use crate::i18n::Lang;
use crate::layout::View;
use luna_ui::palette::Mode;

pub(super) struct RowSpec {
    pub label: &'static str,
    pub hint: &'static str,
    pub control: ControlKind,
}

pub(super) struct CardSpec {
    pub title: &'static str,
    pub rows: Vec<RowSpec>,
}

pub(super) fn specs(tab: SettingsTab, d: &Display) -> Vec<CardSpec> {
    match tab {
        SettingsTab::Appearance => vec![
            CardSpec {
                title: "Theme & Language",
                rows: vec![
                    RowSpec {
                        label: "Theme",
                        hint: "System follows the Windows setting",
                        control: ControlKind::Segmented(&[
                            (Choice::Theme(Mode::System), "System"),
                            (Choice::Theme(Mode::Light), "Light"),
                            (Choice::Theme(Mode::Dark), "Dark"),
                        ]),
                    },
                    RowSpec {
                        label: "Language",
                        hint: "Menus, labels and messages",
                        control: ControlKind::Segmented(&[
                            (Choice::Language(Lang::English), "English"),
                            (Choice::Language(Lang::Vietnamese), "Tiếng Việt"),
                        ]),
                    },
                    RowSpec {
                        label: "Density",
                        hint: "Row height, sidebar and toolbar spacing",
                        control: ControlKind::Segmented(&[
                            (Choice::Density(Density::Normal), "Normal"),
                            (Choice::Density(Density::Compact), "Compact"),
                        ]),
                    },
                ],
            },
            CardSpec {
                title: "Effects & Motion",
                rows: vec![
                    RowSpec {
                        label: "Visual effects",
                        hint: "Mica translucency, shadows, borders and row tinting",
                        control: ControlKind::Toggle {
                            on: d.visual_effects,
                            choice: Choice::VisualEffects(!d.visual_effects),
                        },
                    },
                    RowSpec {
                        label: "Animations",
                        hint: "Smooth scrolling and transition motion",
                        control: ControlKind::Toggle {
                            on: d.smooth_animations,
                            choice: Choice::SmoothAnimations(!d.smooth_animations),
                        },
                    },
                ],
            },
        ],
        SettingsTab::Files => vec![
            CardSpec {
                title: "Layout",
                rows: vec![
                    RowSpec {
                        label: "Default view",
                        hint: "Used for new tabs and windows",
                        control: ControlKind::Segmented(&[
                            (Choice::View(View::Details), "Details"),
                            (Choice::View(View::Grid), "Grid"),
                            (Choice::View(View::Columns), "Columns"),
                        ]),
                    },
                    RowSpec {
                        label: "Columns",
                        hint: "Right-click the column header to pick columns",
                        control: ControlKind::Button {
                            choice: Choice::ResetColumns,
                            label: "Reset",
                        },
                    },
                ],
            },
            CardSpec {
                title: "Visibility",
                rows: vec![
                    RowSpec {
                        label: "Hidden files",
                        hint: "Also Ctrl+H",
                        control: ControlKind::Toggle {
                            on: d.hidden,
                            choice: Choice::Hidden(!d.hidden),
                        },
                    },
                    RowSpec {
                        label: "File extensions",
                        hint: "Show .txt, .jpg… after names",
                        control: ControlKind::Toggle {
                            on: d.extensions,
                            choice: Choice::Extensions(!d.extensions),
                        },
                    },
                    RowSpec {
                        label: "Thumbnails",
                        hint: "Photo and video previews in grid view",
                        control: ControlKind::Toggle {
                            on: d.thumbnails,
                            choice: Choice::Thumbnails(!d.thumbnails),
                        },
                    },
                ],
            },
            CardSpec {
                title: "Deletion",
                rows: vec![RowSpec {
                    label: "Confirm before moving to Recycle Bin",
                    hint: "Ask on Delete; Shift+Delete always asks",
                    control: ControlKind::Toggle {
                        on: d.confirm_recycle,
                        choice: Choice::ConfirmRecycle(!d.confirm_recycle),
                    },
                }],
            },
        ],
        SettingsTab::System => vec![
            CardSpec {
                title: "Search & Launcher",
                rows: vec![
                    RowSpec {
                        label: "Search index",
                        hint: "NTFS index (hides folders you cannot open)",
                        control: ControlKind::Toggle {
                            on: d.search_index,
                            choice: Choice::SearchIndex(!d.search_index),
                        },
                    },
                    RowSpec {
                        label: "Start with Windows",
                        hint: "Keep Win+Alt+E launcher hotkey active",
                        control: ControlKind::Toggle {
                            on: d.autostart,
                            choice: Choice::Autostart(!d.autostart),
                        },
                    },
                ],
            },
            CardSpec {
                title: "Windows Integration",
                rows: vec![RowSpec {
                    label: "Default file manager",
                    hint: "Open folders and Win+E in Luna",
                    control: ControlKind::Segmented(&[
                        (Choice::DefaultFm(false), "Off"),
                        (Choice::DefaultFm(true), "On"),
                        (Choice::RestoreExplorer, "Restore"),
                    ]),
                }],
            },
        ],
        SettingsTab::App => vec![CardSpec {
            title: "Luna Explorer",
            rows: vec![
                RowSpec {
                    label: "Installation",
                    hint: "Start menu, uninstall from Windows Settings",
                    control: ControlKind::Button {
                        choice: Choice::Install,
                        label: "Install",
                    },
                },
                RowSpec {
                    label: "Updates",
                    hint: "Check GitHub releases for new versions",
                    control: ControlKind::Button {
                        choice: Choice::Updates,
                        label: "Updates",
                    },
                },
            ],
        }],
    }
}
