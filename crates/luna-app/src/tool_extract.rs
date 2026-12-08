//! Smart Extract modal overlay UI: Flatten vs Smart Grouping, root extensions, priority groups,
//! output options, and queued archive list.

use crate::i18n::ts;
use crate::textfield::{FieldView, TextField};
use crate::tool_ui;
use luna_core::smart_extract::{ExtractMode, SmartExtractConfig};
use luna_render::{px_rect, RectF};
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtractHit {
    Close,
    Mode(ExtractMode),
    Field(usize), // 0 = root_exts, 1 = out_dir
    ToggleOpenOut,
    ToggleRecycle,
    GetSelected,
    Cancel,
    Apply,
}

#[derive(Clone)]
pub struct ExtractTool {
    pub archives: Vec<String>,
    pub cfg: SmartExtractConfig,
    pub fields: [TextField; 2], // 0 = root exts csv, 1 = output dir
    pub focused: usize,
    pub scroll: f32,
    pub hover: Option<ExtractHit>,
}

impl ExtractTool {
    pub fn new(archives: Vec<String>) -> Self {
        let cfg = SmartExtractConfig::default();
        let root_csv = cfg.root_exts.join(", ");
        Self {
            archives,
            cfg,
            fields: [TextField::new(&root_csv), TextField::new("")],
            focused: 0,
            scroll: 0.0,
            hover: None,
        }
    }

    pub fn sync_cfg(&mut self) {
        self.cfg.root_exts = self.fields[0]
            .text()
            .split([',', ';', ' '])
            .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let out = self.fields[1].text().trim().to_owned();
        self.cfg.out_dir = (!out.is_empty()).then_some(out);
    }
}

struct ExtractGeom {
    card: RectF,
    flat_btn: RectF,
    grp_btn: RectF,
    f_root: RectF,
    f_out: RectF,
    chk_open: RectF,
    chk_rec: RectF,
    list_box: RectF,
    get_btn: RectF,
    cancel_btn: RectF,
    apply_btn: RectF,
}

fn geom(w: f32, h: f32, s: f32) -> ExtractGeom {
    let card = tool_ui::card_rect(w, h, s, 680.0, 470.0);
    let lx = card.left + 16.0 * s;
    let lw = 310.0 * s;
    let mode_y = card.top + 56.0 * s;
    let hw = (lw - 8.0 * s) * 0.5;
    let flat_btn = px_rect(lx, mode_y, lx + hw, mode_y + 30.0 * s);
    let grp_btn = px_rect(lx + hw + 8.0 * s, mode_y, lx + lw, mode_y + 30.0 * s);
    let f_root = px_rect(lx, mode_y + 56.0 * s, lx + lw, mode_y + 84.0 * s);
    let f_out = px_rect(lx, mode_y + 186.0 * s, lx + lw, mode_y + 214.0 * s);
    let chk_open = px_rect(lx, mode_y + 226.0 * s, lx + lw, mode_y + 252.0 * s);
    let chk_rec = px_rect(lx, mode_y + 256.0 * s, lx + lw, mode_y + 282.0 * s);

    let foot_top = card.bottom - 48.0 * s;
    let foot_bot = card.bottom - 14.0 * s;
    let list_box = px_rect(
        lx + lw + 16.0 * s,
        card.top + 56.0 * s,
        card.right - 16.0 * s,
        foot_top - 12.0 * s,
    );
    let get_btn = px_rect(lx, foot_top, lx + 128.0 * s, foot_bot);
    let apply_btn = px_rect(
        card.right - 134.0 * s,
        foot_top,
        card.right - 16.0 * s,
        foot_bot,
    );
    let cancel_btn = px_rect(
        card.right - 230.0 * s,
        foot_top,
        card.right - 142.0 * s,
        foot_bot,
    );
    ExtractGeom {
        card,
        flat_btn,
        grp_btn,
        f_root,
        f_out,
        chk_open,
        chk_rec,
        list_box,
        get_btn,
        cancel_btn,
        apply_btn,
    }
}

pub fn hit_test(st: &ExtractTool, w: f32, h: f32, s: f32, x: f32, y: f32) -> Option<ExtractHit> {
    let g = geom(w, h, s);
    if !tool_ui::contains(g.card, x, y) {
        return None;
    }
    if tool_ui::contains(tool_ui::close_rect(g.card, s), x, y) {
        return Some(ExtractHit::Close);
    }
    if tool_ui::contains(g.flat_btn, x, y) {
        return Some(ExtractHit::Mode(ExtractMode::Flatten));
    }
    if tool_ui::contains(g.grp_btn, x, y) {
        return Some(ExtractHit::Mode(ExtractMode::SmartGrouping));
    }
    if tool_ui::contains(g.f_root, x, y) {
        return Some(ExtractHit::Field(0));
    }
    if tool_ui::contains(g.f_out, x, y) {
        return Some(ExtractHit::Field(1));
    }
    if tool_ui::contains(g.chk_open, x, y) {
        return Some(ExtractHit::ToggleOpenOut);
    }
    if tool_ui::contains(g.chk_rec, x, y) {
        return Some(ExtractHit::ToggleRecycle);
    }
    if tool_ui::contains(g.get_btn, x, y) {
        return Some(ExtractHit::GetSelected);
    }
    if tool_ui::contains(g.cancel_btn, x, y) {
        return Some(ExtractHit::Cancel);
    }
    if tool_ui::contains(g.apply_btn, x, y) && !st.archives.is_empty() {
        return Some(ExtractHit::Apply);
    }
    None
}

pub fn wheel(st: &mut ExtractTool, w: f32, h: f32, s: f32, x: f32, y: f32, delta: i16) -> bool {
    let g = geom(w, h, s);
    if !tool_ui::contains(g.list_box, x, y) {
        return false;
    }
    let row_h = 26.0 * s;
    let vh = (g.list_box.bottom - g.list_box.top - 28.0 * s).max(0.0);
    let max_sc = (st.archives.len() as f32 * row_h - vh).max(0.0);
    st.scroll = (st.scroll - f32::from(delta) / 120.0 * row_h * 3.0).clamp(0.0, max_sc);
    true
}

pub fn paint(p: &mut Painter, w: f32, h: f32, st: &ExtractTool, views: &[FieldView]) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let g = geom(w, h, s);
    tool_ui::paint_modal_frame(
        p,
        w,
        h,
        g.card,
        ts("Smart Extract"),
        "\u{F12B}",
        st.hover == Some(ExtractHit::Close),
    );

    tool_ui::paint_button(
        p,
        g.flat_btn,
        ts("Flatten"),
        st.cfg.mode == ExtractMode::Flatten,
        true,
        st.hover == Some(ExtractHit::Mode(ExtractMode::Flatten)),
    );
    tool_ui::paint_button(
        p,
        g.grp_btn,
        ts("Smart Grouping"),
        st.cfg.mode == ExtractMode::SmartGrouping,
        true,
        st.hover == Some(ExtractHit::Mode(ExtractMode::SmartGrouping)),
    );

    p.text_raw(
        "Root",
        &fonts.header,
        px_rect(
            g.f_root.left,
            g.f_root.top - 18.0 * s,
            g.f_root.right,
            g.f_root.top,
        ),
        pal.text_muted,
    );
    tool_ui::paint_input_box(
        p,
        g.f_root,
        views.first(),
        st.fields[0].text(),
        "exe, obj, fbx",
        st.focused == 0,
    );

    let grp_y0 = g.f_root.bottom + 10.0 * s;
    let grp_y1 = g.f_out.top - 24.0 * s;
    p.draw_card(
        px_rect(g.f_root.left, grp_y0, g.f_root.right, grp_y1),
        6.0 * s,
        pal.surface,
        pal.divider,
    );
    let mut gy = grp_y0 + 6.0 * s;
    for grp in &st.cfg.groups {
        let line = format!("{}: {}", grp.folder, grp.exts.join(", "));
        p.text(
            &line,
            &fonts.header,
            px_rect(
                g.f_root.left + 8.0 * s,
                gy,
                g.f_root.right - 8.0 * s,
                gy + 20.0 * s,
            ),
            pal.text_muted,
        );
        gy += 22.0 * s;
    }

    p.text_raw(
        ts("Output Folder"),
        &fonts.header,
        px_rect(
            g.f_out.left,
            g.f_out.top - 18.0 * s,
            g.f_out.right,
            g.f_out.top,
        ),
        pal.text_muted,
    );
    tool_ui::paint_input_box(
        p,
        g.f_out,
        views.get(1),
        st.fields[1].text(),
        "Same as archive",
        st.focused == 1,
    );

    tool_ui::paint_checkbox(
        p,
        g.chk_open,
        "Open extracted folder",
        st.cfg.open_output,
        st.hover == Some(ExtractHit::ToggleOpenOut),
    );
    tool_ui::paint_checkbox(
        p,
        g.chk_rec,
        "Move archive to Recycle Bin",
        st.cfg.recycle_archive,
        st.hover == Some(ExtractHit::ToggleRecycle),
    );

    p.draw_card(g.list_box, 8.0 * s, pal.surface, pal.divider);
    let hb = g.list_box.top + 28.0 * s;
    p.text_raw(
        &format!("Archives ({})", st.archives.len()),
        &fonts.header,
        px_rect(
            g.list_box.left + 10.0 * s,
            g.list_box.top,
            g.list_box.right - 10.0 * s,
            hb,
        ),
        pal.text_muted,
    );
    p.fill(
        px_rect(
            g.list_box.left + 8.0 * s,
            hb,
            g.list_box.right - 8.0 * s,
            hb + 1.0,
        ),
        pal.divider,
    );
    p.push_clip(px_rect(
        g.list_box.left + 6.0 * s,
        hb + 2.0 * s,
        g.list_box.right - 6.0 * s,
        g.list_box.bottom - 4.0 * s,
    ));
    let row_h = 26.0 * s;
    if st.archives.is_empty() {
        p.text_raw(
            ts("Select items or click Get Selected"),
            &fonts.body,
            px_rect(
                g.list_box.left + 12.0 * s,
                hb + 12.0 * s,
                g.list_box.right - 12.0 * s,
                hb + 40.0 * s,
            ),
            pal.text_muted,
        );
    } else {
        for (i, a) in st.archives.iter().enumerate() {
            let rt = hb + 2.0 * s + i as f32 * row_h - st.scroll;
            let rb = rt + row_h;
            if rb < hb || rt > g.list_box.bottom {
                continue;
            }
            let name = a.rsplit('\\').next().unwrap_or(a);
            p.text(
                name,
                &fonts.header,
                px_rect(
                    g.list_box.left + 10.0 * s,
                    rt,
                    g.list_box.right - 10.0 * s,
                    rb,
                ),
                pal.text,
            );
        }
    }
    p.pop_clip();

    tool_ui::paint_button(
        p,
        g.get_btn,
        ts("Get Selected"),
        false,
        true,
        st.hover == Some(ExtractHit::GetSelected),
    );
    tool_ui::paint_button(
        p,
        g.cancel_btn,
        ts("Cancel"),
        false,
        true,
        st.hover == Some(ExtractHit::Cancel),
    );
    let lbl = if st.archives.is_empty() {
        ts("Extract").to_owned()
    } else {
        format!("{} ({})", ts("Extract"), st.archives.len())
    };
    tool_ui::paint_button(
        p,
        g.apply_btn,
        &lbl,
        true,
        !st.archives.is_empty(),
        st.hover == Some(ExtractHit::Apply),
    );
}

#[cfg(test)]
#[path = "tool_extract_tests.rs"]
mod tests;
