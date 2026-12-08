//! Batch Rename modal overlay UI: rules panel + live conflict-checked before/after preview.

use crate::i18n::ts;
use crate::textfield::{FieldView, TextField};
use crate::tool_ui;
use luna_core::batch_rename::{build_preview, PreviewRow, RenameRule};
use luna_render::{px_rect, RectF};
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameHit {
    Close,
    Field(usize),
    Format,
    AutoNum,
    Reset,
    GetSelected,
    Cancel,
    Apply,
}

pub struct RenameTool {
    pub items: Vec<(String, bool)>,
    pub rule: RenameRule,
    pub fields: [TextField; 6], // Prefix, Suffix, Find, Replace, Remove, StartNum
    pub focused: usize,
    pub rows: Vec<PreviewRow>,
    pub scroll: f32,
    pub hover: Option<RenameHit>,
}

impl RenameTool {
    pub fn new(items: Vec<(String, bool)>) -> Self {
        let mut s = Self {
            items,
            rule: RenameRule::default(),
            fields: [
                TextField::new(""),
                TextField::new(""),
                TextField::new(""),
                TextField::new(""),
                TextField::new(""),
                TextField::new("1"),
            ],
            focused: 0,
            rows: Vec::new(),
            scroll: 0.0,
            hover: None,
        };
        s.sync_preview();
        s
    }

    pub fn set_items(&mut self, items: Vec<(String, bool)>) {
        self.items = items;
        self.scroll = 0.0;
        self.sync_preview();
    }

    pub fn sync_preview(&mut self) {
        self.rule.prefix = self.fields[0].text().to_owned();
        self.rule.suffix = self.fields[1].text().to_owned();
        self.rule.find = self.fields[2].text().to_owned();
        self.rule.replace = self.fields[3].text().to_owned();
        self.rule.remove = self.fields[4].text().to_owned();
        self.rule.start_num = self.fields[5].text().trim().parse::<u32>().unwrap_or(1);
        self.rows = build_preview(&self.items, &self.rule);
    }

    pub fn valid_change_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| r.changed && r.error.is_none())
            .count()
    }

    pub fn has_errors(&self) -> bool {
        self.rows.iter().any(|r| r.error.is_some())
    }

    pub fn reset(&mut self) {
        self.rule = RenameRule::default();
        for (i, tf) in self.fields.iter_mut().enumerate() {
            tf.set_text(if i == 5 { "1" } else { "" });
        }
        self.sync_preview();
    }
}

struct RenameGeom {
    card: RectF,
    fields: [RectF; 6],
    format_btn: RectF,
    autonum_chk: RectF,
    preview_box: RectF,
    reset_btn: RectF,
    get_btn: RectF,
    cancel_btn: RectF,
    apply_btn: RectF,
}

fn slot_rect(x: f32, y: &mut f32, fw: f32, s: f32) -> RectF {
    let r = px_rect(x, *y + 18.0 * s, x + fw, *y + 46.0 * s);
    *y += 52.0 * s;
    r
}

fn geom(w: f32, h: f32, s: f32) -> RenameGeom {
    let card = tool_ui::card_rect(w, h, s, 740.0, 500.0);
    let left_x = card.left + 16.0 * s;
    let left_w = 248.0 * s;
    let mut y = card.top + 54.0 * s;
    let f0 = slot_rect(left_x, &mut y, left_w, s);
    let f1 = slot_rect(left_x, &mut y, left_w, s);
    let fmt_r = slot_rect(left_x, &mut y, left_w, s);
    let mut y_find = y;
    let f2 = slot_rect(left_x, &mut y, (left_w - 8.0 * s) * 0.5, s);
    let f3 = slot_rect(
        left_x + (left_w + 8.0 * s) * 0.5,
        &mut y_find,
        (left_w - 8.0 * s) * 0.5,
        s,
    );
    let f4 = slot_rect(left_x, &mut y, left_w, s);
    let chk = px_rect(left_x, y + 6.0 * s, left_x + 150.0 * s, y + 32.0 * s);
    let f5 = px_rect(
        left_x + 156.0 * s,
        y + 4.0 * s,
        left_x + left_w,
        y + 32.0 * s,
    );

    let foot_top = card.bottom - 48.0 * s;
    let foot_bot = card.bottom - 14.0 * s;
    let preview_box = px_rect(
        left_x + left_w + 18.0 * s,
        card.top + 56.0 * s,
        card.right - 16.0 * s,
        foot_top - 12.0 * s,
    );
    let reset_btn = px_rect(left_x, foot_top, left_x + 84.0 * s, foot_bot);
    let get_btn = px_rect(left_x + 92.0 * s, foot_top, left_x + 216.0 * s, foot_bot);
    let apply_btn = px_rect(
        card.right - 128.0 * s,
        foot_top,
        card.right - 16.0 * s,
        foot_bot,
    );
    let cancel_btn = px_rect(
        card.right - 224.0 * s,
        foot_top,
        card.right - 136.0 * s,
        foot_bot,
    );
    RenameGeom {
        card,
        fields: [f0, f1, f2, f3, f4, f5],
        format_btn: fmt_r,
        autonum_chk: chk,
        preview_box,
        reset_btn,
        get_btn,
        cancel_btn,
        apply_btn,
    }
}

pub fn hit_test(st: &RenameTool, w: f32, h: f32, s: f32, x: f32, y: f32) -> Option<RenameHit> {
    let g = geom(w, h, s);
    if !tool_ui::contains(g.card, x, y) {
        return None;
    }
    if tool_ui::contains(tool_ui::close_rect(g.card, s), x, y) {
        return Some(RenameHit::Close);
    }
    for (i, &r) in g.fields.iter().enumerate() {
        if tool_ui::contains(r, x, y) {
            return Some(RenameHit::Field(i));
        }
    }
    if tool_ui::contains(g.format_btn, x, y) {
        return Some(RenameHit::Format);
    }
    if tool_ui::contains(g.autonum_chk, x, y) {
        return Some(RenameHit::AutoNum);
    }
    if tool_ui::contains(g.reset_btn, x, y) {
        return Some(RenameHit::Reset);
    }
    if tool_ui::contains(g.get_btn, x, y) {
        return Some(RenameHit::GetSelected);
    }
    if tool_ui::contains(g.cancel_btn, x, y) {
        return Some(RenameHit::Cancel);
    }
    if tool_ui::contains(g.apply_btn, x, y) && st.valid_change_count() > 0 && !st.has_errors() {
        return Some(RenameHit::Apply);
    }
    None
}

pub fn wheel(st: &mut RenameTool, w: f32, h: f32, s: f32, x: f32, y: f32, delta: i16) -> bool {
    let g = geom(w, h, s);
    if !tool_ui::contains(g.preview_box, x, y) {
        return false;
    }
    let row_h = 26.0 * s;
    let view_h = (g.preview_box.bottom - g.preview_box.top - 28.0 * s).max(0.0);
    let max_sc = (st.rows.len() as f32 * row_h - view_h).max(0.0);
    let step = -f32::from(delta) / 120.0 * row_h * 3.0;
    st.scroll = (st.scroll + step).clamp(0.0, max_sc);
    true
}

pub fn paint(p: &mut Painter, w: f32, h: f32, st: &RenameTool, views: &[FieldView]) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let g = geom(w, h, s);
    tool_ui::paint_modal_frame(
        p,
        w,
        h,
        g.card,
        ts("Batch Rename"),
        "\u{E8AC}",
        st.hover == Some(RenameHit::Close),
    );
    let labels = ["Prefix", "Suffix", "Find", "Replace", "Remove", "Start #"];
    for (i, &r) in g.fields.iter().enumerate() {
        if i < 5 {
            p.text_raw(
                ts(labels[i]),
                &fonts.header,
                px_rect(r.left, r.top - 18.0 * s, r.right, r.top),
                pal.text_muted,
            );
        }
        tool_ui::paint_input_box(p, r, views.get(i), st.fields[i].text(), "", st.focused == i);
    }
    p.text_raw(
        ts("Format"),
        &fonts.header,
        px_rect(
            g.format_btn.left,
            g.format_btn.top - 18.0 * s,
            g.format_btn.right,
            g.format_btn.top,
        ),
        pal.text_muted,
    );
    tool_ui::paint_button(
        p,
        g.format_btn,
        st.rule.format.label(),
        false,
        true,
        st.hover == Some(RenameHit::Format),
    );
    tool_ui::paint_checkbox(
        p,
        g.autonum_chk,
        "Auto Numbering",
        st.rule.auto_number,
        st.hover == Some(RenameHit::AutoNum),
    );

    p.draw_card(g.preview_box, 8.0 * s, pal.surface, pal.divider);
    let head_bot = g.preview_box.top + 28.0 * s;
    p.text_raw(
        &format!("Preview ({})", st.rows.len()),
        &fonts.header,
        px_rect(
            g.preview_box.left + 12.0 * s,
            g.preview_box.top,
            g.preview_box.right - 12.0 * s,
            head_bot,
        ),
        pal.text_muted,
    );
    p.fill(
        px_rect(
            g.preview_box.left + 8.0 * s,
            head_bot,
            g.preview_box.right - 8.0 * s,
            head_bot + 1.0,
        ),
        pal.divider,
    );
    p.push_clip(px_rect(
        g.preview_box.left + 6.0 * s,
        head_bot + 2.0 * s,
        g.preview_box.right - 6.0 * s,
        g.preview_box.bottom - 4.0 * s,
    ));
    let row_h = 26.0 * s;
    let mid_x = (g.preview_box.left + g.preview_box.right) * 0.5;
    if st.rows.is_empty() {
        p.text_raw(
            ts("Select items or click Get Selected"),
            &fonts.body,
            px_rect(
                g.preview_box.left + 14.0 * s,
                head_bot + 16.0 * s,
                g.preview_box.right - 14.0 * s,
                head_bot + 44.0 * s,
            ),
            pal.text_muted,
        );
    } else {
        for (i, row) in st.rows.iter().enumerate() {
            let rt = head_bot + 2.0 * s + i as f32 * row_h - st.scroll;
            let rb = rt + row_h;
            if rb < head_bot || rt > g.preview_box.bottom {
                continue;
            }
            p.text(
                &row.old_name,
                &fonts.header,
                px_rect(g.preview_box.left + 12.0 * s, rt, mid_x - 8.0 * s, rb),
                pal.text_muted,
            );
            let right_col = if row.error.is_some() {
                pal.danger
            } else if row.changed {
                pal.accent
            } else {
                pal.text_muted
            };
            let rhs = match row.error {
                Some(err) => format!("{} ({err})", row.new_name),
                None => row.new_name.clone(),
            };
            p.text(
                &rhs,
                &fonts.header,
                px_rect(mid_x + 4.0 * s, rt, g.preview_box.right - 12.0 * s, rb),
                right_col,
            );
        }
    }
    p.pop_clip();

    let n_chg = st.valid_change_count();
    let can_apply = n_chg > 0 && !st.has_errors();
    let apply_lbl = if n_chg > 0 {
        format!("{} ({n_chg})", ts("Rename"))
    } else {
        ts("Rename").to_owned()
    };
    for (rect, lbl, primary, enabled, hit) in [
        (g.reset_btn, ts("Reset"), false, true, RenameHit::Reset),
        (
            g.get_btn,
            ts("Get Selected"),
            false,
            true,
            RenameHit::GetSelected,
        ),
        (g.cancel_btn, ts("Cancel"), false, true, RenameHit::Cancel),
        (
            g.apply_btn,
            apply_lbl.as_str(),
            true,
            can_apply,
            RenameHit::Apply,
        ),
    ] {
        tool_ui::paint_button(p, rect, lbl, primary, enabled, st.hover == Some(hit));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_tool_computes_hits_and_applies_preview() {
        let mut st = RenameTool::new(vec![(r"D:\a.txt".into(), false)]);
        st.fields[0].set_text("p_");
        st.sync_preview();
        assert_eq!(st.valid_change_count(), 1);
        assert_eq!(hit_test(&st, 1000.0, 700.0, 1.0, 50.0, 50.0), None);
        let g = geom(1000.0, 700.0, 1.0);
        assert_eq!(
            hit_test(
                &st,
                1000.0,
                700.0,
                1.0,
                g.apply_btn.left + 10.0,
                g.apply_btn.top + 10.0
            ),
            Some(RenameHit::Apply)
        );
        let _ = luna_core::batch_rename::CaseFormat::Keep;
    }
}
