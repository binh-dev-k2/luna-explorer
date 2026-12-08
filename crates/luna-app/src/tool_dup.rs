//! Duplicate Finder modal overlay UI: criteria, min KB, Scan/Stop, grouped duplicate list,
//! and safe Move-selected-to-Recycle-Bin action.

use std::sync::Arc;

use crate::i18n::ts;
use crate::textfield::{FieldView, TextField};
use crate::tool_ui;
use luna_core::dup_finder::{DupGroup, ScanCriteria};
use luna_core::format::bytes as fmt_bytes;
use luna_core::task_ops::TaskControl;
use luna_render::{px_rect, RectF};
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DupHit {
    Close,
    ToggleContent,
    ToggleName,
    ToggleSize,
    MinKb,
    ScanOrStop,
    ToggleFile(usize, usize),
    SelectCopies,
    DeleteSelected,
}

#[derive(Clone)]
pub struct DupTool {
    pub roots: Vec<String>,
    pub crit: ScanCriteria,
    pub min_kb_field: TextField,
    pub scanning: bool,
    pub cancel: Option<Arc<TaskControl>>,
    pub groups: Vec<DupGroup>,
    pub scroll: f32,
    pub hover: Option<DupHit>,
}

impl DupTool {
    pub fn new(roots: Vec<String>) -> Self {
        Self {
            roots,
            crit: ScanCriteria::default(),
            min_kb_field: TextField::new("1"),
            scanning: false,
            cancel: None,
            groups: Vec::new(),
            scroll: 0.0,
            hover: None,
        }
    }

    pub fn sync_min_kb(&mut self) {
        self.crit.min_kb = self.min_kb_field.text().trim().parse::<u64>().unwrap_or(1);
    }

    pub fn selected_paths(&self) -> Vec<String> {
        self.groups
            .iter()
            .flat_map(|g| g.files.iter().filter(|f| f.checked).map(|f| f.path.clone()))
            .collect()
    }

    pub fn select_all_copies(&mut self) {
        for g in &mut self.groups {
            for (i, f) in g.files.iter_mut().enumerate() {
                f.checked = i > 0;
            }
        }
    }
}

struct DupGeom {
    card: RectF,
    chk_content: RectF,
    chk_name: RectF,
    chk_size: RectF,
    min_kb_box: RectF,
    scan_btn: RectF,
    list_box: RectF,
    sel_btn: RectF,
    del_btn: RectF,
}

fn geom(w: f32, h: f32, s: f32) -> DupGeom {
    let card = tool_ui::card_rect(w, h, s, 720.0, 500.0);
    let x0 = card.left + 16.0 * s;
    let y0 = card.top + 54.0 * s;
    let chk_content = px_rect(x0, y0, x0 + 185.0 * s, y0 + 28.0 * s);
    let chk_name = px_rect(x0 + 190.0 * s, y0, x0 + 278.0 * s, y0 + 28.0 * s);
    let chk_size = px_rect(x0 + 284.0 * s, y0, x0 + 360.0 * s, y0 + 28.0 * s);
    let min_kb_box = px_rect(x0 + 440.0 * s, y0, x0 + 506.0 * s, y0 + 28.0 * s);
    let scan_btn = px_rect(
        card.right - 122.0 * s,
        y0 - 1.0 * s,
        card.right - 16.0 * s,
        y0 + 29.0 * s,
    );
    let foot_top = card.bottom - 48.0 * s;
    let foot_bot = card.bottom - 14.0 * s;
    let list_box = px_rect(
        x0,
        y0 + 40.0 * s,
        card.right - 16.0 * s,
        foot_top - 12.0 * s,
    );
    let sel_btn = px_rect(x0, foot_top, x0 + 160.0 * s, foot_bot);
    let del_btn = px_rect(
        card.right - 224.0 * s,
        foot_top,
        card.right - 16.0 * s,
        foot_bot,
    );
    DupGeom {
        card,
        chk_content,
        chk_name,
        chk_size,
        min_kb_box,
        scan_btn,
        list_box,
        sel_btn,
        del_btn,
    }
}

pub fn hit_test(st: &DupTool, w: f32, h: f32, s: f32, x: f32, y: f32) -> Option<DupHit> {
    let g = geom(w, h, s);
    if !tool_ui::contains(g.card, x, y) {
        return None;
    }
    if tool_ui::contains(tool_ui::close_rect(g.card, s), x, y) {
        return Some(DupHit::Close);
    }
    if tool_ui::contains(g.chk_content, x, y) {
        return Some(DupHit::ToggleContent);
    }
    if tool_ui::contains(g.chk_name, x, y) {
        return Some(DupHit::ToggleName);
    }
    if tool_ui::contains(g.chk_size, x, y) {
        return Some(DupHit::ToggleSize);
    }
    if tool_ui::contains(g.min_kb_box, x, y) {
        return Some(DupHit::MinKb);
    }
    if tool_ui::contains(g.scan_btn, x, y) {
        return Some(DupHit::ScanOrStop);
    }
    if tool_ui::contains(g.sel_btn, x, y) && !st.groups.is_empty() {
        return Some(DupHit::SelectCopies);
    }
    if tool_ui::contains(g.del_btn, x, y) && !st.selected_paths().is_empty() {
        return Some(DupHit::DeleteSelected);
    }
    if tool_ui::contains(g.list_box, x, y) {
        let mut cy = g.list_box.top + 6.0 * s - st.scroll;
        let row_h = 26.0 * s;
        for (gi, grp) in st.groups.iter().enumerate() {
            cy += row_h;
            for fi in 0..grp.files.len() {
                if y >= cy && y < cy + row_h {
                    return Some(DupHit::ToggleFile(gi, fi));
                }
                cy += row_h;
            }
            cy += 6.0 * s;
        }
    }
    None
}

pub fn wheel(st: &mut DupTool, w: f32, h: f32, s: f32, x: f32, y: f32, delta: i16) -> bool {
    let g = geom(w, h, s);
    if !tool_ui::contains(g.list_box, x, y) {
        return false;
    }
    let total_rows: usize = st.groups.iter().map(|gr| 1 + gr.files.len()).sum();
    let total_h = total_rows as f32 * 26.0 * s + st.groups.len() as f32 * 6.0 * s;
    let vh = (g.list_box.bottom - g.list_box.top - 12.0 * s).max(0.0);
    let max_sc = (total_h - vh).max(0.0);
    st.scroll = (st.scroll - f32::from(delta) / 120.0 * 78.0 * s).clamp(0.0, max_sc);
    true
}

pub fn paint(p: &mut Painter, w: f32, h: f32, st: &DupTool, view: Option<&FieldView>) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let g = geom(w, h, s);
    tool_ui::paint_modal_frame(
        p,
        w,
        h,
        g.card,
        ts("Duplicate Finder"),
        "\u{E8C8}",
        st.hover == Some(DupHit::Close),
    );

    tool_ui::paint_checkbox(
        p,
        g.chk_content,
        "Match Content",
        st.crit.match_content,
        st.hover == Some(DupHit::ToggleContent),
    );
    tool_ui::paint_checkbox(
        p,
        g.chk_name,
        "Name",
        st.crit.match_name,
        st.hover == Some(DupHit::ToggleName),
    );
    tool_ui::paint_checkbox(
        p,
        g.chk_size,
        "Size",
        st.crit.match_size,
        st.hover == Some(DupHit::ToggleSize),
    );
    p.text_raw(
        "Min KB:",
        &fonts.header,
        px_rect(
            g.chk_size.right + 8.0 * s,
            g.min_kb_box.top,
            g.min_kb_box.left - 4.0 * s,
            g.min_kb_box.bottom,
        ),
        pal.text_muted,
    );
    tool_ui::paint_input_box(p, g.min_kb_box, view, st.min_kb_field.text(), "1", true);
    let scan_lbl = if st.scanning { ts("Stop") } else { ts("Scan") };
    tool_ui::paint_button(
        p,
        g.scan_btn,
        scan_lbl,
        true,
        true,
        st.hover == Some(DupHit::ScanOrStop),
    );

    p.draw_card(g.list_box, 8.0 * s, pal.surface, pal.divider);
    p.push_clip(px_rect(
        g.list_box.left + 6.0 * s,
        g.list_box.top + 4.0 * s,
        g.list_box.right - 6.0 * s,
        g.list_box.bottom - 4.0 * s,
    ));
    if st.groups.is_empty() {
        let msg = if st.scanning {
            "Scanning\u{2026}"
        } else {
            "Click Scan to find duplicates"
        };
        p.text(
            msg,
            &fonts.body,
            px_rect(
                g.list_box.left + 14.0 * s,
                g.list_box.top + 14.0 * s,
                g.list_box.right - 14.0 * s,
                g.list_box.top + 44.0 * s,
            ),
            pal.text_muted,
        );
    } else {
        let mut cy = g.list_box.top + 6.0 * s - st.scroll;
        let rh = 26.0 * s;
        for (gi, grp) in st.groups.iter().enumerate() {
            if cy + rh >= g.list_box.top && cy <= g.list_box.bottom {
                let head = format!(
                    "{} \u{2022} {} ({} files)",
                    grp.label,
                    fmt_bytes(grp.size),
                    grp.files.len()
                );
                p.text(
                    &head,
                    &fonts.header,
                    px_rect(
                        g.list_box.left + 10.0 * s,
                        cy,
                        g.list_box.right - 10.0 * s,
                        cy + rh,
                    ),
                    pal.accent,
                );
            }
            cy += rh;
            for (fi, f) in grp.files.iter().enumerate() {
                if cy + rh >= g.list_box.top && cy <= g.list_box.bottom {
                    let row_r = px_rect(
                        g.list_box.left + 14.0 * s,
                        cy,
                        g.list_box.right - 14.0 * s,
                        cy + rh,
                    );
                    if st.hover == Some(DupHit::ToggleFile(gi, fi)) {
                        p.fill_round(row_r, 4.0 * s, pal.hover);
                    }
                    let mark = if f.checked { "[\u{2713}]" } else { "[ ]" };
                    p.text_raw(
                        &format!("{mark}  {}", f.path),
                        &fonts.header,
                        row_r,
                        pal.text,
                    );
                }
                cy += rh;
            }
            cy += 6.0 * s;
        }
    }
    p.pop_clip();

    let n_sel = st.selected_paths().len();
    tool_ui::paint_button(
        p,
        g.sel_btn,
        ts("Select Duplicates"),
        false,
        !st.groups.is_empty(),
        st.hover == Some(DupHit::SelectCopies),
    );
    let del_lbl = if n_sel > 0 {
        format!("{} ({n_sel})", ts("Move selected to Recycle Bin"))
    } else {
        ts("Move selected to Recycle Bin").to_owned()
    };
    tool_ui::paint_button(
        p,
        g.del_btn,
        &del_lbl,
        true,
        n_sel > 0,
        st.hover == Some(DupHit::DeleteSelected),
    );
}

#[cfg(test)]
#[path = "tool_dup_tests.rs"]
mod tests;
