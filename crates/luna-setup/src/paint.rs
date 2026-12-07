//! Double-buffered GDI rendering for the LunaSetup wizard.

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, FillRect, RoundRect,
    SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DRAW_TEXT_FORMAT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE,
    DT_VCENTER, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT, OUT_DEFAULT_PRECIS, PS_SOLID,
    TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{DrawIconEx, DI_NORMAL, HICON};

use crate::installer::InstallOpts;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    None,
    BtnBrowse,
    ChkDesktop,
    ChkAutostart,
    ChkDefaultFm,
    ChkLaunch,
    BtnPrimary,
    BtnSecondary,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Installing,
    Done,
    Failed,
}

pub struct ViewModel<'a> {
    pub dpi: u32,
    pub opts: &'a InstallOpts,
    pub already_installed: bool,
    pub phase: Phase,
    pub status: &'a str,
    pub hover: Hit,
    pub icon_big: HICON,
}

pub fn sc(dpi: u32, px: i32) -> i32 {
    (px * dpi as i32) / 96
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

pub fn hit_rects(dpi: u32, w: i32, h: i32) -> [(Hit, RECT); 7] {
    let s = |v| sc(dpi, v);
    [
        (Hit::ChkDesktop, rect(s(28), s(150), w - s(28), s(178))),
        (Hit::ChkAutostart, rect(s(28), s(182), w - s(28), s(210))),
        (Hit::ChkDefaultFm, rect(s(28), s(214), w - s(28), s(242))),
        (Hit::ChkLaunch, rect(s(28), s(246), w - s(28), s(274))),
        (
            Hit::BtnSecondary,
            rect(w - s(228), h - s(56), w - s(136), h - s(22)),
        ),
        (
            Hit::BtnPrimary,
            rect(w - s(124), h - s(56), w - s(24), h - s(22)),
        ),
        (Hit::BtnBrowse, rect(w - s(108), s(97), w - s(38), s(127))),
    ]
}

/// # Safety
/// `dc` must be a valid memory DC sized `(w, h)` owned by the caller.
pub unsafe fn draw_scene(dc: HDC, vm: &ViewModel<'_>, w: i32, h: i32) {
    let s = |v| sc(vm.dpi, v);
    let bg = CreateSolidBrush(COLORREF(0x001E_140E));
    let full = rect(0, 0, w, h);
    FillRect(dc, &raw const full, bg);
    let _ = DeleteObject(bg.into());

    let f_title = make_font(s(20), true);
    let f_sub = make_font(s(13), false);
    let f_body = make_font(s(14), false);
    let f_btn = make_font(s(14), true);
    SetBkMode(dc, TRANSPARENT);

    if !vm.icon_big.0.is_null() {
        let _ = DrawIconEx(
            dc,
            s(28),
            s(24),
            vm.icon_big,
            s(48),
            s(48),
            0,
            None,
            DI_NORMAL,
        );
    }

    draw_txt(
        dc,
        f_title,
        0x00FA_F5F0,
        "Luna Explorer",
        rect(s(90), s(24), w - s(24), s(52)),
        DT_LEFT | DT_SINGLELINE,
    );
    let sub = format!(
        "Phiên bản {}  •  Trình quản lý tệp nhanh cho Windows",
        env!("CARGO_PKG_VERSION")
    );
    draw_txt(
        dc,
        f_sub,
        0x00B8_A394,
        &sub,
        rect(s(90), s(52), w - s(24), s(74)),
        DT_LEFT | DT_SINGLELINE,
    );

    let items = hit_rects(vm.dpi, w, h);
    let loc_box = rect(s(28), s(88), w - s(28), s(136));
    draw_round_box(dc, loc_box, s(8), 0x002B_1D16, 0x0047_3328);
    draw_txt(
        dc,
        f_sub,
        0x00B8_A394,
        "Thư mục cài đặt",
        rect(s(40), s(93), w - s(116), s(112)),
        DT_LEFT | DT_SINGLELINE,
    );
    draw_txt(
        dc,
        f_body,
        0x00FA_F5F0,
        &vm.opts.dir.to_string_lossy(),
        rect(s(40), s(112), w - s(116), s(132)),
        DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    let can_browse = vm.phase != Phase::Installing && vm.phase != Phase::Done;
    let browse_bg = if !can_browse {
        0x002B_1D16
    } else if vm.hover == Hit::BtnBrowse {
        0x004D_382D
    } else {
        0x0038_281F
    };
    let browse_fg = if can_browse { 0x00FA_F5F0 } else { 0x0080_7065 };
    draw_round_box(dc, items[6].1, s(6), browse_bg, 0x005E_4638);
    draw_txt(
        dc,
        f_sub,
        browse_fg,
        "Chọn...",
        items[6].1,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    let checks = [
        (
            0,
            vm.opts.desktop_shortcut,
            "Tạo biểu tượng trên Desktop và Start Menu",
        ),
        (
            1,
            vm.opts.autostart,
            "Khởi động nền cùng Windows (mở nhanh Win+Alt+E)",
        ),
        (
            2,
            vm.opts.default_fm,
            "Đặt làm trình quản lý tệp mặc định (thay Win+E)",
        ),
        (
            3,
            vm.opts.launch_after,
            "Mở Luna Explorer ngay sau khi cài đặt xong",
        ),
    ];
    for (idx, checked, label) in checks {
        let (hit, box_rc) = items[idx];
        draw_check(dc, vm.dpi, f_body, box_rc, checked, vm.hover == hit, label);
    }

    let st_color = match vm.phase {
        Phase::Failed => 0x006B_6BFF,
        Phase::Done => 0x009E_E26B,
        _ => 0x00D4_C2B4,
    };
    draw_txt(
        dc,
        f_sub,
        st_color,
        vm.status,
        rect(s(28), s(282), w - s(28), s(306)),
        DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    let sec_lbl = if vm.phase == Phase::Done {
        "Đóng"
    } else {
        "Thoát"
    };
    let sec_bg = if vm.hover == Hit::BtnSecondary {
        0x0045_3228
    } else {
        0x0033_241C
    };
    draw_round_box(dc, items[4].1, s(6), sec_bg, 0x0059_4236);
    draw_txt(
        dc,
        f_btn,
        0x00FA_F5F0,
        sec_lbl,
        items[4].1,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    let pri_lbl = match vm.phase {
        Phase::Ready if vm.already_installed => "Cập nhật",
        Phase::Ready | Phase::Failed => "Cài đặt",
        Phase::Installing => "Đang cài...",
        Phase::Done => "Hoàn tất",
    };
    let pri_bg = if vm.phase == Phase::Installing {
        0x006E_4B2C
    } else if vm.hover == Hit::BtnPrimary {
        0x00F6_9E3B
    } else {
        0x00EB_8425
    };
    draw_round_box(dc, items[5].1, s(6), pri_bg, pri_bg);
    draw_txt(
        dc,
        f_btn,
        0x00FF_FFFF,
        pri_lbl,
        items[5].1,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    for f in [f_title, f_sub, f_body, f_btn] {
        let _ = DeleteObject(f.into());
    }
}

unsafe fn make_font(height: i32, bold: bool) -> HFONT {
    let weight = if bold { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32;
    CreateFontW(
        -height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        u32::from(DEFAULT_PITCH.0 | FF_SWISS.0),
        w!("Segoe UI"),
    )
}

unsafe fn draw_txt(
    dc: HDC,
    font: HFONT,
    bgr: u32,
    text: &str,
    mut rc: RECT,
    flags: DRAW_TEXT_FORMAT,
) {
    let old = SelectObject(dc, font.into());
    SetTextColor(dc, COLORREF(bgr));
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(dc, &mut wide, &raw mut rc, flags);
    SelectObject(dc, old);
}

unsafe fn draw_round_box(dc: HDC, rc: RECT, rad: i32, fill_bgr: u32, border_bgr: u32) {
    let br = CreateSolidBrush(COLORREF(fill_bgr));
    let pen = CreatePen(PS_SOLID, 1, COLORREF(border_bgr));
    let ob = SelectObject(dc, br.into());
    let op = SelectObject(dc, pen.into());
    let _ = RoundRect(dc, rc.left, rc.top, rc.right, rc.bottom, rad * 2, rad * 2);
    SelectObject(dc, ob);
    SelectObject(dc, op);
    let _ = DeleteObject(br.into());
    let _ = DeleteObject(pen.into());
}

unsafe fn draw_check(
    dc: HDC,
    dpi: u32,
    font: HFONT,
    rc: RECT,
    checked: bool,
    hot: bool,
    label: &str,
) {
    let s = |v| sc(dpi, v);
    if hot {
        draw_round_box(dc, rc, s(5), 0x002B_1D16, 0x002B_1D16);
    }
    let box_sz = s(16);
    let bx = rc.left + s(6);
    let by = rc.top + (rc.bottom - rc.top - box_sz) / 2;
    let b_rc = rect(bx, by, bx + box_sz, by + box_sz);
    let (fill, rim) = if checked {
        (0x00EB_8425, 0x00F6_9E3B)
    } else {
        (0x0024_1812, 0x0075_5B4B)
    };
    draw_round_box(dc, b_rc, s(4), fill, rim);
    if checked {
        draw_txt(
            dc,
            font,
            0x00FF_FFFF,
            "✓",
            b_rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }
    let t_rc = rect(bx + box_sz + s(10), rc.top, rc.right - s(6), rc.bottom);
    draw_txt(
        dc,
        font,
        0x00FA_F5F0,
        label,
        t_rc,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
}
