//! Hex / binary viewer: virtual-scrolled 16-byte rows, magic-byte badge, offset jump, copy hex/text.

use luna_core::format;
use luna_core::preview_hex::{format_hex_line, HexPreview, HEX_COLS};
use luna_render::px_rect;
use luna_ui::theme::palette;
use luna_ui::Painter;

use crate::preview_ui_state::{PreviewAction, PreviewUiState};

/// Draws the virtualized hex table and returns content bottom `y`.
pub fn paint_hex(
    p: &mut Painter,
    ui: &mut PreviewUiState,
    hp: &HexPreview,
    area: (f32, f32, f32, f32),
) -> f32 {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let (ax0, ay0, ax1, ay1) = area;
    let w = (ax1 - ax0).max(120.0 * s);
    let mut y = ay0;

    // Detected file type badge + size
    let badge = px_rect(ax0, y, ax0 + w, y + 26.0 * s);
    p.fill_round(badge, 6.0 * s, pal.card);
    let hdr = format!("{} \u{2022} {}", hp.magic_type, format::bytes(hp.file_size));
    p.text_raw(
        &hdr,
        &fonts.header,
        px_rect(ax0 + 8.0 * s, y + 4.0 * s, ax0 + w - 8.0 * s, y + 24.0 * s),
        pal.accent,
    );
    y += 32.0 * s;

    // Toolbar row: Offset jump input + prev/next page + Copy Hex + Copy Text
    let row_h = 26.0 * s;
    let jump_w = (w * 0.34).max(76.0 * s);
    let jump_rc = px_rect(ax0, y, ax0 + jump_w, y + row_h);
    p.fill_round(jump_rc, 5.0 * s, pal.card);
    if ui.hex_editing {
        p.stroke_round(jump_rc, 5.0 * s, pal.accent, 1.2 * s);
    }
    let jtxt = if ui.hex_editing {
        format!("{}|", ui.hex_offset_input)
    } else {
        format!("@ {}", ui.hex_offset_input)
    };
    p.text_raw(
        &jtxt,
        &fonts.mono_sm,
        px_rect(
            jump_rc.left + 6.0 * s,
            y + 4.0 * s,
            jump_rc.right - 4.0 * s,
            y + row_h,
        ),
        pal.text,
    );
    ui.hits.push((jump_rc, PreviewAction::HexJumpFocus));

    let mut bx = jump_rc.right + 4.0 * s;
    let btns = [
        ("\u{E70E}", PreviewAction::HexPrevPage, 24.0 * s),
        ("\u{E70D}", PreviewAction::HexNextPage, 24.0 * s),
        ("Hex", PreviewAction::HexCopyHex, 42.0 * s),
        ("Txt", PreviewAction::HexCopyText, 40.0 * s),
    ];
    for (label, act, bw) in btns {
        if bx + bw > ax0 + w {
            break;
        }
        let rc = px_rect(bx, y, bx + bw, y + row_h);
        let hot = ui.hot.as_ref() == Some(&act);
        p.fill_round(rc, 5.0 * s, if hot { pal.card_hover } else { pal.card });
        p.text(label, &fonts.caption, rc, pal.text);
        ui.hits.push((rc, act));
        bx += bw + 4.0 * s;
    }
    y += row_h + 8.0 * s;

    // Virtual hex grid box
    let box_bottom = ay1.max(y + 120.0 * s);
    let grid_rc = px_rect(ax0, y, ax0 + w, box_bottom);
    p.fill_round(grid_rc, 8.0 * s, pal.card);

    let line_h = 19.0 * s;
    let max_vis = (((box_bottom - y - 12.0 * s) / line_h).floor() as usize).max(1);
    let bytes = if !ui.hex_bytes.is_empty() {
        &ui.hex_bytes
    } else {
        &hp.bytes
    };
    let start_off = if !ui.hex_bytes.is_empty() {
        ui.hex_window_start
    } else {
        hp.start_offset
    };

    for (row_idx, chunk) in bytes.chunks(HEX_COLS).take(max_vis).enumerate() {
        let ry = y + 6.0 * s + row_idx as f32 * line_h;
        let row_rc = px_rect(ax0 + 4.0 * s, ry, ax0 + w - 4.0 * s, ry + line_h);
        if ui.hex_sel_row == Some(row_idx) {
            p.fill_round(row_rc, 4.0 * s, pal.selected);
        }
        ui.hits.push((row_rc, PreviewAction::HexSelectRow(row_idx)));

        let row_off = start_off + (row_idx * HEX_COLS) as u64;
        let (off_s, hex_s, asc_s) = format_hex_line(row_off, chunk);
        let show_ascii = w >= 380.0 * s;
        let line = if show_ascii {
            format!("{off_s}  {hex_s}  {asc_s}")
        } else if w >= 290.0 * s {
            format!("{} {hex_s}", &off_s[4..])
        } else {
            format!("{} {}", &off_s[4..], hex_s.trim_end())
        };
        p.text_raw(
            &line,
            &fonts.mono_sm,
            px_rect(ax0 + 8.0 * s, ry + 1.0 * s, ax0 + w - 8.0 * s, ry + line_h),
            pal.text,
        );
    }

    ui.max_scroll = 0.0;
    box_bottom + 8.0 * s
}
