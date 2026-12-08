//! Executable safety & signature card: Authenticode/Catalog trust badge, arch, version info, MoTW,
//! background SHA-256 progress, and manual VirusTotal hash lookup.

use luna_core::format;
use luna_core::preview_sign::{ExeSafetyInfo, TrustSeverity, TrustState};
use luna_render::{px_rect, rgba};
use luna_ui::theme::palette;
use luna_ui::Painter;

use crate::preview_ui_state::{PreviewAction, PreviewUiState, ShaState};

pub fn paint_sign(
    p: &mut Painter,
    ui: &mut PreviewUiState,
    sig: &ExeSafetyInfo,
    area: (f32, f32, f32, f32),
) -> f32 {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let (ax0, ay0, ax1, _) = area;
    let w = (ax1 - ax0).max(120.0 * s);
    let mut y = ay0;

    let (status_label, fg, bg) = match &sig.trust {
        TrustState::Valid => (
            crate::i18n::ts("Valid Authenticode Signature"),
            rgba(74, 210, 120, 1.0),
            rgba(30, 82, 50, 0.45),
        ),
        TrustState::CatalogValid => (
            crate::i18n::ts("Valid (Windows Catalog)"),
            rgba(74, 210, 120, 1.0),
            rgba(30, 82, 50, 0.45),
        ),
        TrustState::Unsigned => (
            crate::i18n::ts("Not Digitally Signed"),
            pal.text_muted,
            pal.card,
        ),
        TrustState::InvalidSignature => (
            crate::i18n::ts("Invalid Signature"),
            rgba(245, 95, 95, 1.0),
            rgba(110, 28, 28, 0.55),
        ),
        TrustState::Revoked => (
            crate::i18n::ts("Certificate Revoked"),
            rgba(245, 95, 95, 1.0),
            rgba(110, 28, 28, 0.55),
        ),
        TrustState::UntrustedRoot => (
            crate::i18n::ts("Untrusted Root Certificate"),
            rgba(245, 185, 70, 1.0),
            rgba(105, 72, 16, 0.50),
        ),
        TrustState::Error(_) => (
            crate::i18n::ts("Verification Error"),
            rgba(245, 185, 70, 1.0),
            rgba(105, 72, 16, 0.50),
        ),
    };

    let banner_h = if sig.publisher.is_empty() && sig.signed_at.is_empty() {
        38.0 * s
    } else {
        64.0 * s
    };
    let banner = px_rect(ax0, y, ax0 + w, y + banner_h);
    p.fill_round(banner, 8.0 * s, bg);
    p.stroke_round(banner, 8.0 * s, fg, 1.0 * s);
    p.text_raw(
        status_label,
        &fonts.header,
        px_rect(
            ax0 + 12.0 * s,
            y + 8.0 * s,
            ax0 + w - 10.0 * s,
            y + 30.0 * s,
        ),
        fg,
    );
    if !sig.publisher.is_empty() || !sig.signed_at.is_empty() {
        let sub = match (sig.publisher.is_empty(), sig.signed_at.is_empty()) {
            (false, false) => format!("{} \u{2022} {}", sig.publisher, sig.signed_at),
            (false, true) => sig.publisher.clone(),
            _ => sig.signed_at.clone(),
        };
        p.text_raw(
            &sub,
            &fonts.caption_left,
            px_rect(
                ax0 + 12.0 * s,
                y + 32.0 * s,
                ax0 + w - 10.0 * s,
                y + 58.0 * s,
            ),
            pal.text,
        );
    }
    y += banner_h + 10.0 * s;

    // Security & binary metadata rows
    let motw = match sig.zone_id {
        Some(z) if z >= 3 => crate::i18n::ts("Downloaded from Internet (ZoneId >= 3)"),
        Some(_) => crate::i18n::ts("Local / Intranet zone"),
        None => crate::i18n::ts("No Mark of the Web"),
    };
    let mut rows: Vec<(&'static str, String)> = vec![
        ("Architecture", sig.arch.clone()),
        ("Size", format::bytes(sig.file_size)),
        ("Origin", motw.to_owned()),
    ];
    if !sig.product.is_empty() {
        rows.push(("Product", sig.product.clone()));
    }
    if !sig.company.is_empty() {
        rows.push(("Company", sig.company.clone()));
    }
    if !sig.file_version.is_empty() {
        rows.push(("Version", sig.file_version.clone()));
    }
    for (k, v) in rows {
        p.text(
            k,
            &fonts.header,
            px_rect(ax0, y, ax0 + 88.0 * s, y + 20.0 * s),
            pal.text_muted,
        );
        let col = if k == "Origin" && sig.zone_id.is_some_and(|z| z >= 3) {
            rgba(245, 185, 70, 1.0)
        } else {
            let _ = TrustSeverity::Danger;
            pal.text
        };
        p.text_raw(
            &v,
            &fonts.body,
            px_rect(ax0 + 90.0 * s, y, ax0 + w, y + 20.0 * s),
            col,
        );
        y += 22.0 * s;
    }
    y += 8.0 * s;

    // SHA-256 background hashing + manual VirusTotal lookup
    match &ui.sha_state {
        ShaState::Idle | ShaState::Failed => {
            let btn = px_rect(ax0, y, ax0 + w, y + 32.0 * s);
            let hot = ui.hot == Some(PreviewAction::SignComputeSha);
            p.fill_round(btn, 6.0 * s, if hot { pal.card_hover } else { pal.card });
            p.text("Calculate SHA-256", &fonts.header_center, btn, pal.accent);
            ui.hits.push((btn, PreviewAction::SignComputeSha));
            y += 38.0 * s;
        }
        ShaState::Running { done, total } => {
            let pct = if *total > 0 {
                (*done as f32 / *total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let prog = px_rect(ax0, y, ax0 + w - 74.0 * s, y + 30.0 * s);
            p.fill_round(prog, 6.0 * s, pal.card);
            p.fill_round(
                px_rect(
                    prog.left,
                    prog.top,
                    prog.left + (prog.right - prog.left) * pct,
                    prog.bottom,
                ),
                6.0 * s,
                pal.accent,
            );
            let txt = format!("{}%", (pct * 100.0).round() as u32);
            p.text_raw(&txt, &fonts.caption, prog, pal.text);
            let cancel_rc = px_rect(ax0 + w - 68.0 * s, y, ax0 + w, y + 30.0 * s);
            p.fill_round(cancel_rc, 6.0 * s, pal.card);
            p.text("Cancel", &fonts.caption, cancel_rc, pal.text);
            ui.hits.push((cancel_rc, PreviewAction::SignCancelSha));
            y += 36.0 * s;
        }
        ShaState::Done(hash) => {
            let box_rc = px_rect(ax0, y, ax0 + w, y + 40.0 * s);
            p.fill_round(box_rc, 6.0 * s, pal.card);
            p.text_raw(
                hash,
                &fonts.mono_sm,
                px_rect(ax0 + 8.0 * s, y + 4.0 * s, ax0 + w - 8.0 * s, y + 36.0 * s),
                pal.text,
            );
            y += 46.0 * s;
            let vt = px_rect(ax0, y, ax0 + w, y + 32.0 * s);
            let act = PreviewAction::SignLookupVt(hash.clone());
            let hot = ui.hot.as_ref() == Some(&act);
            p.fill_round(vt, 6.0 * s, if hot { pal.card_hover } else { pal.card });
            p.text("Lookup Hash Online", &fonts.header_center, vt, pal.accent);
            ui.hits.push((vt, act));
            y += 38.0 * s;
        }
    }
    ui.max_scroll = 0.0;
    y
}
