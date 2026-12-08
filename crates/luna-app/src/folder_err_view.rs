//! Actionable explanation page painted when opening a folder fails, plus pointer handlers
//! for folder-error buttons, Git trust banner, and Drive Info preview buttons.

use super::*;
use luna_core::folder_error::FolderAccessReason;
use luna_render::{px_rect, RectF};
use luna_ui::palette::on_accent;
use luna_ui::theme::palette;
use luna_ui::Painter;

#[path = "folder_err_ctl.rs"]
mod ctl;

pub(super) const WM_FOLDER_REASON: u32 = WM_APP + 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderErrAction {
    OpenTarget(String),
    OpenAsAdmin,
    UnlockBitLocker(String),
    NetworkSignIn(String),
    GoUp,
}

pub fn reason_copy(r: &FolderAccessReason) -> (&'static str, &'static str, String) {
    let vi = crate::i18n::vi();
    match r {
        FolderAccessReason::OtherAccount => (
            "\u{E77B}",
            if vi {
                "Thư mục của tài khoản khác"
            } else {
                "Another account's folder"
            },
            if vi {
                "Thư mục này thuộc về hồ sơ người dùng Windows khác nên bị chặn truy cập."
            } else {
                "This folder belongs to another Windows user profile."
            }
            .to_owned(),
        ),
        FolderAccessReason::LegacyJunction { target } => (
            "\u{E8DA}",
            if vi {
                "Liên kết tương thích cũ (Junction)"
            } else {
                "Legacy compatibility junction"
            },
            match target {
                Some(t) => {
                    if vi {
                        format!("Windows chuyển hướng lối tắt cũ này tới: {t}")
                    } else {
                        format!("Windows redirects this legacy folder to: {t}")
                    }
                }
                None => if vi {
                    "Đây là điểm nối tương thích ngược của Windows (không liệt kê trực tiếp)."
                } else {
                    "Windows compatibility junction (cannot be listed directly)."
                }
                .to_owned(),
            },
        ),
        FolderAccessReason::AdminRequired => (
            "\u{E72E}",
            if vi {
                "Cần quyền Quản trị viên (Admin)"
            } else {
                "Administrator permission required"
            },
            if vi {
                "Bạn có thể mở bằng trình quản lý/quyền Admin để truy cập thư mục này."
            } else {
                "Elevated administrator privileges are required to view this folder."
            }
            .to_owned(),
        ),
        FolderAccessReason::SystemProtected => (
            "\u{EA18}",
            if vi {
                "Thư mục bảo vệ bởi hệ thống Windows"
            } else {
                "Protected Windows system folder"
            },
            if vi {
                "Hệ điều hành bảo vệ nghiêm ngặt thư mục này (SYSTEM / TrustedInstaller)."
            } else {
                "This directory is reserved and protected by Windows."
            }
            .to_owned(),
        ),
        FolderAccessReason::BitLockerLocked { drive } => (
            "\u{E72E}",
            if vi {
                "Ổ đĩa BitLocker đang khóa"
            } else {
                "BitLocker drive is locked"
            },
            if vi {
                format!("Ổ {drive} đang được mã hóa BitLocker. Hãy mở khóa bằng hộp thoại Windows.")
            } else {
                format!("Drive {drive} is locked by BitLocker. Unlock it using Windows.")
            },
        ),
        FolderAccessReason::NetworkAuthRequired { path } => (
            "\u{E8CE}",
            if vi {
                "Thư mục mạng yêu cầu đăng nhập"
            } else {
                "Network credentials required"
            },
            if vi {
                format!("Cần tài khoản hợp lệ để truy cập {path}.")
            } else {
                format!("Sign in with valid network credentials for {path}.")
            },
        ),
        FolderAccessReason::NotFound => (
            "\u{E783}",
            if vi {
                "Thư mục không còn tồn tại"
            } else {
                "Folder no longer exists"
            },
            if vi {
                "Đường dẫn này đã bị di chuyển, đổi tên hoặc thiết bị vừa ngắt kết nối."
            } else {
                "This path was moved, renamed, or disconnected."
            }
            .to_owned(),
        ),
        FolderAccessReason::Other(msg) => (
            "\u{E783}",
            if vi {
                "Không thể mở thư mục"
            } else {
                "Cannot open folder"
            },
            msg.clone(),
        ),
    }
}

pub fn actions_for(r: &FolderAccessReason) -> Vec<(&'static str, FolderErrAction)> {
    let mut v = Vec::new();
    match r {
        FolderAccessReason::LegacyJunction { target: Some(t) } => {
            v.push((
                crate::i18n::ts("Open target"),
                FolderErrAction::OpenTarget(t.clone()),
            ));
        }
        FolderAccessReason::AdminRequired => {
            v.push((
                crate::i18n::ts("Open as administrator"),
                FolderErrAction::OpenAsAdmin,
            ));
        }
        FolderAccessReason::BitLockerLocked { drive } => {
            v.push((
                crate::i18n::ts("Unlock"),
                FolderErrAction::UnlockBitLocker(drive.clone()),
            ));
        }
        FolderAccessReason::NetworkAuthRequired { path } => {
            v.push((
                crate::i18n::ts("Sign in"),
                FolderErrAction::NetworkSignIn(path.clone()),
            ));
        }
        _ => {}
    }
    v.push((crate::i18n::ts("Go Up"), FolderErrAction::GoUp));
    v
}

pub fn paint(
    p: &mut Painter,
    w: f32,
    h: f32,
    reason: &FolderAccessReason,
    hot: Option<&FolderErrAction>,
    hits: &mut Vec<(RectF, FolderErrAction)>,
) {
    hits.clear();
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let (glyph, title, detail) = reason_copy(reason);
    let cw = (w - 48.0 * s).min(460.0 * s);
    let cx = (w - cw) / 2.0;
    let cy = 12.0 * s;
    let card = px_rect(cx, cy, cx + cw, (h - 12.0 * s).min(cy + 200.0 * s));
    p.draw_shadow(card, 10.0 * s);
    p.fill_round(card, 10.0 * s, pal.surface);
    p.stroke_round(card, 10.0 * s, pal.stroke, 1.0 * s);

    p.text(
        glyph,
        &fonts.icons,
        px_rect(cx + 22.0 * s, cy + 22.0 * s, cx + 56.0 * s, cy + 56.0 * s),
        pal.accent,
    );
    p.text(
        title,
        &fonts.title,
        px_rect(
            cx + 64.0 * s,
            cy + 24.0 * s,
            cx + cw - 20.0 * s,
            cy + 54.0 * s,
        ),
        pal.text,
    );
    p.text_raw(
        &detail,
        &fonts.caption_left,
        px_rect(
            cx + 22.0 * s,
            cy + 68.0 * s,
            cx + cw - 22.0 * s,
            cy + 136.0 * s,
        ),
        pal.text_muted,
    );

    let acts = actions_for(reason);
    let mut bx = cx + 22.0 * s;
    let by = cy + 148.0 * s;
    for (idx, (lbl, act)) in acts.into_iter().enumerate() {
        let bw = if idx == 0 { 190.0 * s } else { 100.0 * s };
        let r = px_rect(bx, by, bx + bw, by + 32.0 * s);
        let is_hot = hot == Some(&act);
        let primary = idx == 0;
        let bg = if primary {
            if is_hot {
                pal.hover
            } else {
                pal.accent
            }
        } else if is_hot {
            pal.hover
        } else {
            pal.card
        };
        let fg = if primary && !is_hot {
            on_accent(pal.accent)
        } else {
            pal.text
        };
        p.fill_round(r, 6.0 * s, bg);
        p.text(lbl, &fonts.header_center, r, fg);
        hits.push((r, act));
        bx += bw + 10.0 * s;
    }
}
