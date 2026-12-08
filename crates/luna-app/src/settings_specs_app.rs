//! Settings specs for Launcher and About & Updates tabs (split to keep specs files compact).

use std::borrow::Cow;

use super::settings_specs::{CardSpec, RowSpec};
use super::{Choice, ControlKind, SettingsContext};
use crate::display::Display;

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
    let mut cards = vec![CardSpec {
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
    }];
    if !ctx.hidden_launcher.is_empty() {
        let mut hrows = vec![RowSpec::simple(
            "Hidden launcher results",
            "Restore all hidden apps or folders",
            ControlKind::Button {
                choice: Choice::ClearLauncherHidden,
                label: "Restore all",
            },
        )];
        for (i, path) in ctx.hidden_launcher.iter().enumerate() {
            hrows.push(RowSpec {
                label: Cow::Owned(path.clone()),
                hint: Cow::Borrowed("Hidden from Launcher"),
                label_raw: true,
                hint_raw: false,
                control: ControlKind::Button {
                    choice: Choice::UnhideLauncherItem(i),
                    label: "Restore",
                },
            });
        }
        cards.push(CardSpec {
            title: "Hidden Results",
            rows: hrows,
        });
    }
    cards
}

pub(super) fn benchmark_specs(ctx: &SettingsContext) -> Vec<CardSpec> {
    let mut rows = vec![RowSpec {
        label: Cow::Borrowed("Performance Benchmark"),
        hint: Cow::Owned(if ctx.bench_status.is_empty() {
            crate::i18n::ts("Run fixed tests in D:\\tmp\\luna_bench_data (1k/10k/100k folders, 100 thumbnails, index search)").to_owned()
        } else {
            ctx.bench_status.clone()
        }),
        label_raw: false,
        hint_raw: true,
        control: ControlKind::Button {
            choice: if ctx.bench_running {
                Choice::StopBenchmark
            } else {
                Choice::RunBenchmark
            },
            label: if ctx.bench_running {
                "Stop Benchmark"
            } else {
                "Run Benchmark"
            },
        },
    }];
    if let Some(ref r) = ctx.bench_report {
        rows.push(RowSpec {
            label: Cow::Borrowed("Folder 1k / 10k / 100k"),
            hint: Cow::Owned(format!(
                "{:.1} ms / {:.1} ms / {:.1} ms",
                r.dir_1k_ms, r.dir_10k_ms, r.dir_100k_ms
            )),
            label_raw: false,
            hint_raw: true,
            control: ControlKind::Button {
                choice: Choice::RunBenchmark,
                label: "Run Benchmark",
            },
        });
        rows.push(RowSpec {
            label: Cow::Borrowed("100 JPEG Thumbnails"),
            hint: Cow::Owned(format!("{:.1} ms", r.thumbs_100_ms)),
            label_raw: false,
            hint_raw: true,
            control: ControlKind::Button {
                choice: Choice::RunBenchmark,
                label: "Run Benchmark",
            },
        });
        rows.push(RowSpec {
            label: Cow::Borrowed("SoA Index Search"),
            hint: Cow::Owned(format!(
                "{:.1} ms ({} hits)",
                r.index_search_ms, r.index_hits
            )),
            label_raw: false,
            hint_raw: true,
            control: ControlKind::Button {
                choice: Choice::RunBenchmark,
                label: "Run Benchmark",
            },
        });
    }
    vec![CardSpec {
        title: "Benchmark",
        rows,
    }]
}

pub(super) fn app_specs(ctx: &SettingsContext) -> Vec<CardSpec> {
    let mut log_rows = vec![RowSpec::simple(
        "Clear administrator log",
        "Remove recorded UAC actions from admin_ops.log",
        ControlKind::Button {
            choice: Choice::ClearAdminLog,
            label: "Clear",
        },
    )];
    for e in ctx.admin_logs.iter().take(12) {
        log_rows.push(RowSpec {
            label: Cow::Owned(format!("{} • {} ({})", e.timestamp, e.op, e.result)),
            hint: Cow::Owned(e.path.clone()),
            label_raw: true,
            hint_raw: true,
            control: ControlKind::Button {
                choice: Choice::Close,
                label: "OK",
            },
        });
    }
    vec![
        CardSpec {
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
        },
        CardSpec {
            title: "Administrator Log",
            rows: log_rows,
        },
    ]
}
