//! Fluent 2 two-pane categorized Settings model, layout geometry, scrolling, and hit-testing.

use std::borrow::Cow;

use crate::display::Display;

#[path = "settings_choice.rs"]
mod settings_choice;
#[path = "settings_paint.rs"]
mod settings_paint;
#[path = "settings_paint_controls.rs"]
mod settings_paint_controls;
#[path = "settings_specs.rs"]
mod settings_specs;
#[path = "settings_specs_app.rs"]
mod settings_specs_app;
#[path = "settings_specs_extra.rs"]
mod settings_specs_extra;

pub use settings_choice::{selected, Choice, SettingsTab, TABS};
pub use settings_paint::{paint_animated, SettingsAnim};
use settings_specs::specs;

pub type Rect = (f32, f32, f32, f32);

/// Dynamic runtime context rendered alongside static `Display` options in Settings.
#[derive(Clone, Debug, Default)]
pub struct SettingsContext {
    pub scroll: f32,
    pub thumb_cache_bytes: u64,
    pub index_excludes: Vec<String>,
    pub index_count: usize,
    pub index_building: bool,
    pub index_battery_paused: bool,
    pub launcher_hotkey: String,
    pub recording_hotkey: bool,
    pub hotkey_msg: Option<String>,
    pub hidden_launcher: Vec<String>,
    pub admin_logs: Vec<luna_core::admin_log::AdminLogEntry>,
    pub bench_running: bool,
    pub bench_status: String,
    pub bench_report: Option<crate::app::bench_ctl::BenchReport>,
}

pub enum ControlKind {
    Toggle {
        on: bool,
        choice: Choice,
    },
    Segmented(&'static [(Choice, &'static str)]),
    Button {
        choice: Choice,
        label: &'static str,
    },
    ReorderToggle {
        on: bool,
        toggle: Choice,
        up: Choice,
        can_up: bool,
    },
    HotkeyBox {
        text: String,
        recording: bool,
        reset: Choice,
    },
}

pub struct RowView {
    pub label: Cow<'static, str>,
    pub hint: Cow<'static, str>,
    pub label_raw: bool,
    pub hint_raw: bool,
    pub rect: Rect,
    pub control: ControlKind,
}

pub struct CardView {
    pub title: &'static str,
    pub title_rect: Rect,
    pub rect: Rect,
    pub rows: Vec<RowView>,
}

pub struct HitTarget {
    pub choice: Choice,
    pub rect: Rect,
}

pub struct PanelLayout {
    pub card: Rect,
    pub rail_x1: f32,
    pub nav: Vec<(SettingsTab, Rect)>,
    pub close: Rect,
    pub header: Rect,
    pub view_top: f32,
    pub view_bottom: f32,
    pub scroll: f32,
    pub max_scroll: f32,
    pub content_h: f32,
    pub cards: Vec<CardView>,
    pub hits: Vec<HitTarget>,
}

pub(super) const CARD_W_DIP: f32 = 820.0;
pub(super) const CARD_H_DIP: f32 = 560.0;
pub(super) const RAIL_W_DIP: f32 = 204.0;
const NAV_H_DIP: f32 = 38.0;
const ROW_H_DIP: f32 = 54.0;
const BTN_W_DIP: f32 = 88.0;

pub(super) fn seg_width_dip(opts: &[(Choice, &str)]) -> f32 {
    if opts.len() >= 4 {
        64.0
    } else {
        76.0
    }
}

pub fn card_rect(w: f32, h: f32, s: f32) -> Rect {
    let cw = (w - 40.0 * s).min(CARD_W_DIP * s);
    let ch = (h - 32.0 * s).min(CARD_H_DIP * s);
    let (x, y) = ((w - cw) * 0.5, (h - ch) * 0.5);
    (x, y, x + cw, y + ch)
}

pub fn build_layout(
    w: f32,
    h: f32,
    s: f32,
    tab: SettingsTab,
    d: &Display,
    ctx: &SettingsContext,
) -> PanelLayout {
    let card @ (x0, y0, x1, y1) = card_rect(w, h, s);
    let rail_x1 = x0 + RAIL_W_DIP * s;
    let close = (x1 - 44.0 * s, y0 + 12.0 * s, x1 - 12.0 * s, y0 + 44.0 * s);
    let mut hits = vec![HitTarget {
        choice: Choice::Close,
        rect: close,
    }];
    let mut nav = Vec::with_capacity(TABS.len());
    for (i, &t) in TABS.iter().enumerate() {
        let ny = y0 + 74.0 * s + i as f32 * (NAV_H_DIP + 4.0) * s;
        let nr = (x0 + 10.0 * s, ny, rail_x1 - 10.0 * s, ny + NAV_H_DIP * s);
        nav.push((t, nr));
        hits.push(HitTarget {
            choice: Choice::Tab(t),
            rect: nr,
        });
    }
    let cx0 = rail_x1 + 24.0 * s;
    let cx1 = x1 - 24.0 * s;
    let header = (cx0, y0 + 18.0 * s, close.0 - 8.0 * s, y0 + 52.0 * s);
    let view_top = header.3 + 4.0 * s;
    let view_bottom = y1 - 8.0 * s;
    let specs_list = specs(tab, d, ctx);
    let total_h: f32 = specs_list
        .iter()
        .map(|sp| 28.0 * s + sp.rows.len() as f32 * ROW_H_DIP * s + 14.0 * s)
        .sum();
    let max_scroll = (total_h - (view_bottom - view_top)).max(0.0);
    let scroll = ctx.scroll.clamp(0.0, max_scroll);
    let mut y = view_top + 6.0 * s - scroll;
    let mut cards = Vec::with_capacity(specs_list.len());
    for spec in specs_list {
        let title_rect = (cx0 + 2.0 * s, y, cx1, y + 24.0 * s);
        y += 28.0 * s;
        let box_top = y;
        let mut rows = Vec::with_capacity(spec.rows.len());
        for row in spec.rows {
            let rr = (cx0, y, cx1, y + ROW_H_DIP * s);
            let rx = cx1 - 16.0 * s;
            let visible = rr.3 > view_top && rr.1 < view_bottom;
            if visible {
                push_row_hits(&row.control, rx, y, s, view_top, view_bottom, &mut hits);
            }
            rows.push(RowView {
                label: row.label,
                hint: row.hint,
                label_raw: row.label_raw,
                hint_raw: row.hint_raw,
                rect: rr,
                control: row.control,
            });
            y += ROW_H_DIP * s;
        }
        cards.push(CardView {
            title: spec.title,
            title_rect,
            rect: (cx0, box_top, cx1, y),
            rows,
        });
        y += 14.0 * s;
    }
    PanelLayout {
        card,
        rail_x1,
        nav,
        close,
        header,
        view_top,
        view_bottom,
        scroll,
        max_scroll,
        content_h: total_h,
        cards,
        hits,
    }
}

fn push_row_hits(
    control: &ControlKind,
    rx: f32,
    y: f32,
    s: f32,
    vtop: f32,
    vbot: f32,
    hits: &mut Vec<HitTarget>,
) {
    let clamp_r = |(a, b, c, d): Rect| (a, b.max(vtop), c, d.min(vbot));
    match control {
        ControlKind::Toggle { choice, .. } => {
            hits.push(HitTarget {
                choice: *choice,
                rect: clamp_r((
                    rx - 90.0 * s,
                    y + 10.0 * s,
                    rx,
                    y + ROW_H_DIP * s - 10.0 * s,
                )),
            });
        }
        ControlKind::Segmented(opts) => {
            let sw = seg_width_dip(opts) * s;
            let mut sx = rx - opts.len() as f32 * sw;
            for &(choice, _) in *opts {
                let sr = clamp_r((sx, y + 9.0 * s, sx + sw, y + ROW_H_DIP * s - 9.0 * s));
                hits.push(HitTarget { choice, rect: sr });
                sx += sw;
            }
        }
        ControlKind::Button { choice, .. } => {
            let br = clamp_r((
                rx - BTN_W_DIP * s,
                y + 12.0 * s,
                rx,
                y + ROW_H_DIP * s - 12.0 * s,
            ));
            hits.push(HitTarget {
                choice: *choice,
                rect: br,
            });
        }
        ControlKind::ReorderToggle {
            toggle, up, can_up, ..
        } => {
            if *can_up {
                hits.push(HitTarget {
                    choice: *up,
                    rect: clamp_r((
                        rx - 130.0 * s,
                        y + 12.0 * s,
                        rx - 96.0 * s,
                        y + ROW_H_DIP * s - 12.0 * s,
                    )),
                });
            }
            hits.push(HitTarget {
                choice: *toggle,
                rect: clamp_r((
                    rx - 90.0 * s,
                    y + 10.0 * s,
                    rx,
                    y + ROW_H_DIP * s - 10.0 * s,
                )),
            });
        }
        ControlKind::HotkeyBox { reset, .. } => {
            hits.push(HitTarget {
                choice: Choice::RecordHotkey,
                rect: clamp_r((
                    rx - 224.0 * s,
                    y + 11.0 * s,
                    rx - 96.0 * s,
                    y + ROW_H_DIP * s - 11.0 * s,
                )),
            });
            hits.push(HitTarget {
                choice: *reset,
                rect: clamp_r((
                    rx - 88.0 * s,
                    y + 11.0 * s,
                    rx,
                    y + ROW_H_DIP * s - 11.0 * s,
                )),
            });
        }
    }
}

pub fn hit(
    w: f32,
    h: f32,
    s: f32,
    tab: SettingsTab,
    d: &Display,
    ctx: &SettingsContext,
    (x, y): (f32, f32),
) -> Option<Choice> {
    let layout = build_layout(w, h, s, tab, d, ctx);
    let (x0, y0, x1, y1) = layout.card;
    if x < x0 || x >= x1 || y < y0 || y >= y1 {
        return Some(Choice::Close);
    }
    layout
        .hits
        .into_iter()
        .find(|t| x >= t.rect.0 && x < t.rect.2 && y >= t.rect.1 && y < t.rect.3)
        .map(|t| t.choice)
}

#[cfg(test)]
#[path = "settings_panel_tests.rs"]
mod tests;
