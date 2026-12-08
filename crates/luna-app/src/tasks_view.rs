//! Floating Tasks Queue card geometry, hit-testing, and Direct2D painting.

use crate::i18n::ts;
use luna_core::format::bytes as fmt_bytes;
use luna_core::task_ops::{format_elapsed, format_speed, TaskRecord, TaskState};
use luna_render::{px_rect, rgba, Color};
use luna_ui::theme::palette;
use luna_ui::Painter;

pub const POPUP_W_DIP: f32 = 348.0;
const HEADER_H_DIP: f32 = 36.0;
const COLLAPSED_CARD_DIP: f32 = 64.0;
const EXPANDED_CARD_DIP: f32 = 122.0;
const EXPANDED_ERR_CARD_DIP: f32 = 140.0;
const CARD_GAP_DIP: f32 = 6.0;
const MAX_BODY_DIP: f32 = 280.0;
const PAD_DIP: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskHit {
    ClearAll,
    Collapse,
    ToggleExpand(u64),
    PauseResume(u64),
    Cancel(u64),
    Dismiss(u64),
}

pub fn card_height(t: &TaskRecord, s: f32) -> f32 {
    if t.expanded {
        let has_err = matches!(&t.state, TaskState::Failed(msg) if !msg.is_empty());
        (if has_err {
            EXPANDED_ERR_CARD_DIP
        } else {
            EXPANDED_CARD_DIP
        }) * s
    } else {
        COLLAPSED_CARD_DIP * s
    }
}

pub fn body_content_height(tasks: &[TaskRecord], s: f32) -> f32 {
    if tasks.is_empty() {
        return 44.0 * s;
    }
    let cards: f32 = tasks.iter().map(|t| card_height(t, s)).sum();
    let gaps = (tasks.len().saturating_sub(1)) as f32 * CARD_GAP_DIP * s;
    cards + gaps
}

pub fn popup_size(tasks: &[TaskRecord], s: f32) -> (f32, f32) {
    let w = (POPUP_W_DIP * s).round();
    let body = body_content_height(tasks, s).min(MAX_BODY_DIP * s);
    let h = ((HEADER_H_DIP + PAD_DIP * 1.5) * s + body).round();
    (w, h)
}

pub fn max_scroll(tasks: &[TaskRecord], s: f32) -> f32 {
    (body_content_height(tasks, s) - MAX_BODY_DIP * s).max(0.0)
}

pub fn popup_origin(win_w: f32, status_y: f32, w: f32, h: f32, s: f32) -> (f32, f32) {
    let x = (win_w - w - 12.0 * s).max(8.0 * s);
    let y = (status_y - h - 8.0 * s).max(8.0 * s);
    (x, y)
}

pub fn hit_test(
    tasks: &[TaskRecord],
    px: f32,
    py: f32,
    scroll: f32,
    x: f32,
    y: f32,
    s: f32,
) -> Option<TaskHit> {
    let (w, h) = popup_size(tasks, s);
    if x < px || x >= px + w || y < py || y >= py + h {
        return None;
    }
    let (lx, ly) = (x - px, y - py);
    let head_h = HEADER_H_DIP * s;
    if ly < head_h {
        if lx >= w - 34.0 * s {
            return Some(TaskHit::Collapse);
        }
        if lx >= w - 108.0 * s && tasks.iter().any(|t| !t.state.is_active()) {
            return Some(TaskHit::ClearAll);
        }
        return None;
    }
    let body_top = head_h + 2.0 * s;
    let body_h = body_content_height(tasks, s).min(MAX_BODY_DIP * s);
    if ly < body_top || ly >= body_top + body_h {
        return None;
    }
    let mut cy = body_top - scroll;
    for t in tasks {
        let ch = card_height(t, s);
        if ly >= cy && ly < cy + ch {
            let row_top = cy + 6.0 * s;
            if ly < row_top + 26.0 * s {
                if t.state.is_active() {
                    if lx >= w - 36.0 * s && lx < w - 12.0 * s {
                        return Some(TaskHit::Cancel(t.id));
                    }
                    if lx >= w - 64.0 * s && lx < w - 38.0 * s {
                        return Some(TaskHit::PauseResume(t.id));
                    }
                } else if lx >= w - 36.0 * s && lx < w - 12.0 * s {
                    return Some(TaskHit::Dismiss(t.id));
                }
                if lx >= 10.0 * s && lx < w - 68.0 * s {
                    return Some(TaskHit::ToggleExpand(t.id));
                }
            } else {
                return Some(TaskHit::ToggleExpand(t.id));
            }
            return None;
        }
        cy += ch + CARD_GAP_DIP * s;
    }
    None
}

pub fn paint(
    p: &mut Painter,
    w: f32,
    h: f32,
    tasks: &[TaskRecord],
    scroll: f32,
    hover: Option<TaskHit>,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let bg = Color {
        a: 1.0,
        ..pal.overlay_bg
    };
    let border = if luna_ui::palette::effects() {
        pal.stroke
    } else {
        pal.divider
    };
    p.draw_card(px_rect(0.0, 0.0, w, h), 10.0 * s, bg, border);
    let head_h = HEADER_H_DIP * s;
    let title = format!("{} ({})", ts("Tasks"), tasks.len());
    p.text_raw(
        &title,
        &fonts.header,
        px_rect(14.0 * s, 0.0, w - 110.0 * s, head_h),
        pal.text,
    );

    if tasks.iter().any(|t| !t.state.is_active()) {
        let cr = px_rect(w - 108.0 * s, 6.0 * s, w - 38.0 * s, head_h - 6.0 * s);
        if hover == Some(TaskHit::ClearAll) {
            p.fill_round(cr, 5.0 * s, pal.hover);
        }
        p.text_raw(ts("Clear All"), &fonts.header, cr, pal.text_muted);
    }
    let vr = px_rect(w - 34.0 * s, 6.0 * s, w - 10.0 * s, head_h - 6.0 * s);
    if hover == Some(TaskHit::Collapse) {
        p.fill_round(vr, 5.0 * s, pal.hover);
    }
    p.text_raw("\u{E70D}", &fonts.icons, vr, pal.text_muted);

    let body_top = head_h + 2.0 * s;
    let body_bot = (h - PAD_DIP * 0.75 * s).max(body_top + 1.0);
    p.push_clip(px_rect(8.0 * s, body_top, w - 8.0 * s, body_bot));
    if tasks.is_empty() {
        p.text(
            ts("No active tasks"),
            &fonts.body,
            px_rect(14.0 * s, body_top, w - 14.0 * s, body_bot),
            pal.text_muted,
        );
    } else {
        let mut cy = body_top - scroll;
        for t in tasks {
            let ch = card_height(t, s);
            if cy + ch >= body_top && cy <= body_bot {
                paint_card(p, w, cy, ch, t, hover);
            }
            cy += ch + CARD_GAP_DIP * s;
        }
    }
    p.pop_clip();
}

fn paint_card(p: &mut Painter, w: f32, top: f32, h: f32, t: &TaskRecord, hover: Option<TaskHit>) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    p.draw_card(
        px_rect(10.0 * s, top, w - 10.0 * s, top + h),
        7.0 * s,
        pal.surface,
        pal.divider,
    );
    let chev = if t.expanded { "\u{E70D}" } else { "\u{E76C}" };
    p.text_raw(
        chev,
        &fonts.icons,
        px_rect(16.0 * s, top + 6.0 * s, 32.0 * s, top + 28.0 * s),
        pal.text_muted,
    );
    p.text_raw(
        &t.title,
        &fonts.header,
        px_rect(34.0 * s, top + 6.0 * s, w - 72.0 * s, top + 28.0 * s),
        pal.text,
    );
    if t.state.is_active() {
        let pr = px_rect(w - 64.0 * s, top + 6.0 * s, w - 40.0 * s, top + 28.0 * s);
        if hover == Some(TaskHit::PauseResume(t.id)) {
            p.fill_round(pr, 4.0 * s, pal.hover);
        }
        let p_glyph = if t.state == TaskState::Paused {
            "\u{E768}"
        } else {
            "\u{E769}"
        };
        p.text_raw(p_glyph, &fonts.icons, pr, pal.text);

        let cr = px_rect(w - 36.0 * s, top + 6.0 * s, w - 14.0 * s, top + 28.0 * s);
        if hover == Some(TaskHit::Cancel(t.id)) {
            p.fill_round(cr, 4.0 * s, pal.hover);
        }
        p.text_raw("\u{E711}", &fonts.icons, cr, pal.danger);
    } else {
        let dr = px_rect(w - 36.0 * s, top + 6.0 * s, w - 14.0 * s, top + 28.0 * s);
        if hover == Some(TaskHit::Dismiss(t.id)) {
            p.fill_round(dr, 4.0 * s, pal.hover);
        }
        p.text_raw("\u{E711}", &fonts.icons, dr, pal.text_muted);
    }

    let bar_top = top + 33.0 * s;
    let bar_rect = px_rect(18.0 * s, bar_top, w - 18.0 * s, bar_top + 4.0 * s);
    p.fill_round(bar_rect, 2.0 * s, pal.track);
    let frac = t.fraction();
    if frac > 0.0 {
        let fill_w = (bar_rect.right - bar_rect.left) * frac;
        let fill_col = match &t.state {
            TaskState::Completed => rgba(94, 186, 125, 0.95),
            TaskState::Failed(_) | TaskState::Cancelled => pal.danger,
            _ => pal.accent,
        };
        p.fill_round(
            px_rect(
                bar_rect.left,
                bar_rect.top,
                bar_rect.left + fill_w.max(4.0 * s),
                bar_rect.bottom,
            ),
            2.0 * s,
            fill_col,
        );
    }

    let metrics = format_metrics(t);
    p.text_raw(
        &metrics,
        &fonts.header,
        px_rect(18.0 * s, top + 40.0 * s, w - 96.0 * s, top + 60.0 * s),
        pal.text_muted,
    );
    let st_text = match &t.state {
        TaskState::Running => ts("Running"),
        TaskState::Paused => ts("Paused"),
        TaskState::Completed => ts("Completed"),
        TaskState::Failed(_) => ts("Failed"),
        TaskState::Cancelled => ts("Cancelled"),
    };
    let st_col = match &t.state {
        TaskState::Completed => rgba(94, 186, 125, 0.95),
        TaskState::Failed(_) | TaskState::Cancelled => pal.danger,
        TaskState::Running => pal.accent,
        TaskState::Paused => pal.text_muted,
    };
    p.text_raw(
        st_text,
        &fonts.body_right,
        px_rect(w - 94.0 * s, top + 40.0 * s, w - 18.0 * s, top + 60.0 * s),
        st_col,
    );

    if t.expanded {
        let dtop = top + 64.0 * s;
        p.draw_card(
            px_rect(16.0 * s, dtop, w - 16.0 * s, top + h - 8.0 * s),
            5.0 * s,
            pal.card,
            pal.divider,
        );
        let from_line = format!("{}: {}", ts("From"), t.from_path);
        let to_line = format!("{}: {}", ts("To"), t.to_path);
        let spd_line = format!("{}: {}", ts("Avg Speed"), format_speed(t.avg_speed_bps));
        let tm_line = format!("{}: {}", ts("Time"), format_elapsed(t.elapsed_ms));
        p.text(
            &from_line,
            &fonts.header,
            px_rect(22.0 * s, dtop + 2.0 * s, w - 22.0 * s, dtop + 18.0 * s),
            pal.text_muted,
        );
        p.text(
            &to_line,
            &fonts.header,
            px_rect(22.0 * s, dtop + 18.0 * s, w - 22.0 * s, dtop + 34.0 * s),
            pal.text_muted,
        );
        p.text(
            &spd_line,
            &fonts.header,
            px_rect(22.0 * s, dtop + 34.0 * s, w * 0.58, dtop + 50.0 * s),
            pal.text_muted,
        );
        p.text_raw(
            &tm_line,
            &fonts.body_right,
            px_rect(w * 0.55, dtop + 34.0 * s, w - 22.0 * s, dtop + 50.0 * s),
            pal.text_muted,
        );
        if let TaskState::Failed(err) = &t.state {
            if !err.is_empty() {
                let err_line = format!("{}: {err}", ts("Error"));
                p.text_raw(
                    &err_line,
                    &fonts.header,
                    px_rect(22.0 * s, dtop + 51.0 * s, w - 22.0 * s, dtop + 68.0 * s),
                    pal.danger,
                );
            }
        }
    }
}

fn format_metrics(t: &TaskRecord) -> String {
    if t.bytes_total > 0 {
        format!(
            "{} / {} ({}/{} {})",
            fmt_bytes(t.bytes_done),
            fmt_bytes(t.bytes_total),
            t.items_done,
            t.items_total,
            ts("items")
        )
    } else if t.items_total > 0 {
        format!("{}/{} {}", t.items_done, t.items_total, ts("items"))
    } else {
        String::new()
    }
}

#[cfg(test)]
#[path = "tasks_view_tests.rs"]
mod tests;
