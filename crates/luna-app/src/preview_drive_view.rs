//! Drive details card painted inside Preview Pane when inspecting a drive from Home or Sidebar.

use luna_core::drive_info::{BitLockerState, DriveDetails};
use luna_core::format;
use luna_core::places::DriveKind;
use luna_render::{px_rect, RectF};
use luna_ui::theme::palette;
use luna_ui::Painter;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DriveAction {
    Unlock(String),
    Eject(String, DriveKind),
    AutoPlay(String),
    Format(String),
    Disconnect(String),
}

pub fn paint(
    p: &mut Painter,
    w: f32,
    h: f32,
    d: &DriveDetails,
    close_hot: bool,
    hot: Option<&DriveAction>,
    hits: &mut Vec<(RectF, DriveAction)>,
) {
    hits.clear();
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let pad = 16.0 * s;
    p.fill(px_rect(0.0, 0.0, w, h), pal.surface);
    let close = crate::preview_pane::close_rect(w, s);
    let cr = px_rect(close.0, close.1, close.2, close.3);
    if close_hot {
        p.fill_round(cr, 5.0 * s, pal.hover);
    }
    p.text("\u{E711}", &fonts.icons, cr, pal.text_muted);

    let mut y = 20.0 * s;
    let kind_str = match d.kind {
        DriveKind::Fixed => crate::i18n::ts("Local disk"),
        DriveKind::Removable => crate::i18n::ts("USB / Removable"),
        DriveKind::Network => crate::i18n::ts("Network drive"),
        DriveKind::Optical => crate::i18n::ts("Optical (CD/DVD)"),
        DriveKind::Other => crate::i18n::ts("Drive"),
    };
    let letter = d.root.trim_end_matches('\\');
    let title = if d.label.is_empty() {
        format!("{kind_str} ({letter})")
    } else {
        format!("{} ({letter})", d.label)
    };
    p.text(
        &title,
        &fonts.title,
        px_rect(pad, y, close.0 - 8.0 * s, y + 26.0 * s),
        pal.text,
    );
    y += 34.0 * s;

    // Usage bar
    if d.total > 0 {
        let bar = px_rect(pad, y, w - pad, y + 8.0 * s);
        p.fill_round(bar, 4.0 * s, pal.card);
        if let Some(frac) = d.used_fraction() {
            let fill_w = (w - pad * 2.0) * frac.clamp(0.0, 1.0);
            if fill_w > 2.0 * s {
                p.fill_round(
                    px_rect(pad, y, pad + fill_w, y + 8.0 * s),
                    4.0 * s,
                    pal.accent,
                );
            }
        }
        y += 14.0 * s;
        let cap = format!(
            "{} / {} ({} {})",
            format::bytes(d.used()),
            format::bytes(d.total),
            format::bytes(d.free),
            crate::i18n::ts("free")
        );
        p.text(
            &cap,
            &fonts.caption_left,
            px_rect(pad, y, w - pad, y + 18.0 * s),
            pal.text_muted,
        );
        y += 26.0 * s;
    }

    let bl_text = match d.bitlocker {
        BitLockerState::Disabled => crate::i18n::ts("BitLocker: Off"),
        BitLockerState::Enabled => crate::i18n::ts("BitLocker: On"),
        BitLockerState::Locked => crate::i18n::ts("BitLocker: Locked"),
        BitLockerState::Unknown => crate::i18n::ts("BitLocker: Unknown"),
    };
    let rows: Vec<(&str, String)> = vec![
        (crate::i18n::ts("Type"), kind_str.to_owned()),
        (
            crate::i18n::ts("File system"),
            if d.filesystem.is_empty() {
                "-".into()
            } else {
                d.filesystem.clone()
            },
        ),
        (
            crate::i18n::ts("Cluster size"),
            if d.cluster_size > 0 {
                format!("{} B", d.cluster_size)
            } else {
                "-".into()
            },
        ),
        (
            crate::i18n::ts("Serial"),
            if d.serial == 0 {
                "-".into()
            } else {
                d.serial_formatted()
            },
        ),
        (crate::i18n::ts("Protection"), bl_text.to_owned()),
    ];
    for (k, val) in rows {
        p.text(
            k,
            &fonts.caption_left,
            px_rect(pad, y, pad + 115.0 * s, y + 20.0 * s),
            pal.text_muted,
        );
        p.text(
            &val,
            &fonts.caption_left,
            px_rect(pad + 118.0 * s, y, w - pad, y + 20.0 * s),
            pal.text,
        );
        y += 22.0 * s;
    }

    y += 10.0 * s;
    let mut actions: Vec<(&str, DriveAction)> = Vec::new();
    if d.bitlocker == BitLockerState::Locked {
        actions.push((
            crate::i18n::ts("Unlock"),
            DriveAction::Unlock(d.root.clone()),
        ));
    }
    if luna_core::drive_eject::is_ejectable(d.kind) {
        actions.push((
            crate::i18n::ts("Eject"),
            DriveAction::Eject(d.root.clone(), d.kind),
        ));
        actions.push((
            crate::i18n::ts("Open AutoPlay"),
            DriveAction::AutoPlay(d.root.clone()),
        ));
    }
    if d.kind == DriveKind::Network {
        actions.push((
            crate::i18n::ts("Disconnect"),
            DriveAction::Disconnect(d.root.clone()),
        ));
    }
    if !d.is_system && d.kind != DriveKind::Network && d.kind != DriveKind::Optical {
        actions.push((
            crate::i18n::ts("Format\u{2026}"),
            DriveAction::Format(d.root.clone()),
        ));
    }
    let mut bx = pad;
    for (lbl, act) in actions {
        let bw = (w - pad * 2.0).min(150.0 * s);
        if bx + bw > w - pad {
            bx = pad;
            y += 34.0 * s;
        }
        let r = px_rect(bx, y, bx + bw, y + 28.0 * s);
        let is_hot = hot == Some(&act);
        p.fill_round(r, 6.0 * s, if is_hot { pal.hover } else { pal.card });
        p.text(lbl, &fonts.header_center, r, pal.text);
        hits.push((r, act));
        bx += bw + 8.0 * s;
    }
}
