//! Image Converter modal overlay UI: format, quality, max-edge resize, output folder, queue.

use crate::i18n::ts;
use crate::textfield::{FieldView, TextField};
use crate::tool_ui;
use luna_core::img_convert::{ConvertOptions, OutFormat};
use luna_render::{px_rect, RectF};
use luna_ui::theme::palette;
use luna_ui::Painter;

const QUALITIES: [u8; 5] = [60, 75, 85, 95, 100];
const EDGES: [Option<u32>; 4] = [None, Some(1024), Some(1920), Some(3840)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImgConvHit {
    Close,
    Format(OutFormat),
    Quality(u8),
    MaxEdge(Option<u32>),
    OutDir,
    GetSelected,
    Cancel,
    Apply,
}

#[derive(Clone)]
pub struct ImgConvTool {
    pub files: Vec<String>,
    pub opt: ConvertOptions,
    pub out_field: TextField,
    pub scroll: f32,
    pub hover: Option<ImgConvHit>,
}

impl ImgConvTool {
    pub fn new(files: Vec<String>) -> Self {
        Self {
            files,
            opt: ConvertOptions::default(),
            out_field: TextField::new(""),
            scroll: 0.0,
            hover: None,
        }
    }

    pub fn sync_opt(&mut self) {
        let dir = self.out_field.text().trim().to_owned();
        self.opt.out_dir = (!dir.is_empty()).then_some(dir);
    }
}

struct ConvGeom {
    card: RectF,
    fmt_btns: [RectF; 5],
    qual_btns: [RectF; 5],
    edge_btns: [RectF; 4],
    f_out: RectF,
    list_box: RectF,
    get_btn: RectF,
    cancel_btn: RectF,
    apply_btn: RectF,
}

fn geom(w: f32, h: f32, s: f32) -> ConvGeom {
    let card = tool_ui::card_rect(w, h, s, 680.0, 450.0);
    let lx = card.left + 16.0 * s;
    let lw = 310.0 * s;
    let mut y = card.top + 56.0 * s;
    let fmt_w = (lw - 4.0 * 4.0 * s) / 5.0;
    let fmt_btns = std::array::from_fn(|i| {
        let x0 = lx + i as f32 * (fmt_w + 4.0 * s);
        px_rect(x0, y + 18.0 * s, x0 + fmt_w, y + 46.0 * s)
    });
    y += 58.0 * s;
    let qual_btns = std::array::from_fn(|i| {
        let x0 = lx + i as f32 * (fmt_w + 4.0 * s);
        px_rect(x0, y + 18.0 * s, x0 + fmt_w, y + 46.0 * s)
    });
    y += 58.0 * s;
    let edge_w = (lw - 3.0 * 4.0 * s) / 4.0;
    let edge_btns = std::array::from_fn(|i| {
        let x0 = lx + i as f32 * (edge_w + 4.0 * s);
        px_rect(x0, y + 18.0 * s, x0 + edge_w, y + 46.0 * s)
    });
    y += 58.0 * s;
    let f_out = px_rect(lx, y + 18.0 * s, lx + lw, y + 46.0 * s);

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
    ConvGeom {
        card,
        fmt_btns,
        qual_btns,
        edge_btns,
        f_out,
        list_box,
        get_btn,
        cancel_btn,
        apply_btn,
    }
}

pub fn hit_test(st: &ImgConvTool, w: f32, h: f32, s: f32, x: f32, y: f32) -> Option<ImgConvHit> {
    let g = geom(w, h, s);
    if !tool_ui::contains(g.card, x, y) {
        return None;
    }
    if tool_ui::contains(tool_ui::close_rect(g.card, s), x, y) {
        return Some(ImgConvHit::Close);
    }
    for (i, &r) in g.fmt_btns.iter().enumerate() {
        if tool_ui::contains(r, x, y) {
            return Some(ImgConvHit::Format(OutFormat::ALL[i]));
        }
    }
    if st.opt.format.supports_quality() {
        for (i, &r) in g.qual_btns.iter().enumerate() {
            if tool_ui::contains(r, x, y) {
                return Some(ImgConvHit::Quality(QUALITIES[i]));
            }
        }
    }
    for (i, &r) in g.edge_btns.iter().enumerate() {
        if tool_ui::contains(r, x, y) {
            return Some(ImgConvHit::MaxEdge(EDGES[i]));
        }
    }
    if tool_ui::contains(g.f_out, x, y) {
        return Some(ImgConvHit::OutDir);
    }
    if tool_ui::contains(g.get_btn, x, y) {
        return Some(ImgConvHit::GetSelected);
    }
    if tool_ui::contains(g.cancel_btn, x, y) {
        return Some(ImgConvHit::Cancel);
    }
    if tool_ui::contains(g.apply_btn, x, y) && !st.files.is_empty() {
        return Some(ImgConvHit::Apply);
    }
    None
}

pub fn wheel(st: &mut ImgConvTool, w: f32, h: f32, s: f32, x: f32, y: f32, delta: i16) -> bool {
    let g = geom(w, h, s);
    if !tool_ui::contains(g.list_box, x, y) {
        return false;
    }
    let row_h = 26.0 * s;
    let vh = (g.list_box.bottom - g.list_box.top - 28.0 * s).max(0.0);
    let max_sc = (st.files.len() as f32 * row_h - vh).max(0.0);
    st.scroll = (st.scroll - f32::from(delta) / 120.0 * row_h * 3.0).clamp(0.0, max_sc);
    true
}

pub fn paint(p: &mut Painter, w: f32, h: f32, st: &ImgConvTool, view: Option<&FieldView>) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let g = geom(w, h, s);
    tool_ui::paint_modal_frame(
        p,
        w,
        h,
        g.card,
        ts("Image Converter"),
        "\u{EB9F}",
        st.hover == Some(ImgConvHit::Close),
    );

    p.text_raw(
        ts("Output Format"),
        &fonts.header,
        px_rect(
            g.fmt_btns[0].left,
            g.fmt_btns[0].top - 18.0 * s,
            g.fmt_btns[4].right,
            g.fmt_btns[0].top,
        ),
        pal.text_muted,
    );
    for (i, &fmt) in OutFormat::ALL.iter().enumerate() {
        tool_ui::paint_button(
            p,
            g.fmt_btns[i],
            fmt.label(),
            st.opt.format == fmt,
            true,
            st.hover == Some(ImgConvHit::Format(fmt)),
        );
    }

    p.text_raw(
        ts("Quality"),
        &fonts.header,
        px_rect(
            g.qual_btns[0].left,
            g.qual_btns[0].top - 18.0 * s,
            g.qual_btns[4].right,
            g.qual_btns[0].top,
        ),
        pal.text_muted,
    );
    let q_on = st.opt.format.supports_quality();
    for (i, &q) in QUALITIES.iter().enumerate() {
        let lbl = format!("{q}%");
        tool_ui::paint_button(
            p,
            g.qual_btns[i],
            &lbl,
            q_on && st.opt.quality == q,
            q_on,
            st.hover == Some(ImgConvHit::Quality(q)),
        );
    }

    p.text_raw(
        "Max Edge",
        &fonts.header,
        px_rect(
            g.edge_btns[0].left,
            g.edge_btns[0].top - 18.0 * s,
            g.edge_btns[3].right,
            g.edge_btns[0].top,
        ),
        pal.text_muted,
    );
    for (i, &edge) in EDGES.iter().enumerate() {
        let lbl = edge.map_or_else(|| "Orig".into(), |e| format!("{e}"));
        tool_ui::paint_button(
            p,
            g.edge_btns[i],
            &lbl,
            st.opt.max_edge == edge,
            true,
            st.hover == Some(ImgConvHit::MaxEdge(edge)),
        );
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
        view,
        st.out_field.text(),
        "Same as source",
        true,
    );

    p.draw_card(g.list_box, 8.0 * s, pal.surface, pal.divider);
    let hb = g.list_box.top + 28.0 * s;
    p.text_raw(
        &format!("Images ({})", st.files.len()),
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
    for (i, f) in st.files.iter().enumerate() {
        let rt = hb + 2.0 * s + i as f32 * row_h - st.scroll;
        let rb = rt + row_h;
        if rb < hb || rt > g.list_box.bottom {
            continue;
        }
        let name = f.rsplit('\\').next().unwrap_or(f);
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
    p.pop_clip();

    tool_ui::paint_button(
        p,
        g.get_btn,
        ts("Get Selected"),
        false,
        true,
        st.hover == Some(ImgConvHit::GetSelected),
    );
    tool_ui::paint_button(
        p,
        g.cancel_btn,
        ts("Cancel"),
        false,
        true,
        st.hover == Some(ImgConvHit::Cancel),
    );
    let lbl = if st.files.is_empty() {
        ts("Convert").to_owned()
    } else {
        format!("{} ({})", ts("Convert"), st.files.len())
    };
    tool_ui::paint_button(
        p,
        g.apply_btn,
        &lbl,
        true,
        !st.files.is_empty(),
        st.hover == Some(ImgConvHit::Apply),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imgconv_tool_hit_tests_formats_and_apply() {
        let st = ImgConvTool::new(vec![r"D:\a.png".into()]);
        let g = geom(1000.0, 700.0, 1.0);
        assert_eq!(
            hit_test(
                &st,
                1000.0,
                700.0,
                1.0,
                g.fmt_btns[1].left + 10.0,
                g.fmt_btns[1].top + 10.0
            ),
            Some(ImgConvHit::Format(OutFormat::Jpeg))
        );
        assert_eq!(
            hit_test(
                &st,
                1000.0,
                700.0,
                1.0,
                g.apply_btn.left + 10.0,
                g.apply_btn.top + 10.0
            ),
            Some(ImgConvHit::Apply)
        );
    }
}
