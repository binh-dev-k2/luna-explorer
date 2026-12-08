//! Media (Video & Audio) preview UI: transport bar, seek scrubber, volume slider, audio cover/tags.

use luna_core::preview_media::{format_time_secs, AudioMeta};
use luna_render::{px_rect, rgba, Color, RectF};
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, D2D1_INTERPOLATION_MODE_LINEAR,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use crate::preview_media_ctl::MediaPlayer;
use crate::preview_ui_state::{PreviewAction, PreviewUiState};

/// Draws video placeholder/controls OR audio album art + metadata + controls.
/// Returns the rectangle (in surface coordinates) where `MediaPlayer` should place `video_visual`.
#[allow(clippy::too_many_arguments)]
pub fn paint_media(
    p: &mut Painter,
    ui: &mut PreviewUiState,
    player: Option<&MediaPlayer>,
    audio: Option<&AudioMeta>,
    is_video: bool,
    area: (f32, f32, f32, f32),
) -> (Option<RectF>, f32) {
    let s = p.scale;
    let pal = palette();
    let fonts = p.fonts;
    let (ax0, ay0, ax1, _) = area;
    let w = (ax1 - ax0).max(80.0 * s);
    let mut y = ay0;

    let mut video_rect = None;
    if is_video {
        let vh = (w * 9.0 / 16.0).clamp(130.0 * s, 300.0 * s);
        let vr = px_rect(ax0, y, ax0 + w, y + vh);
        p.fill_round(vr, 8.0 * s, rgba(16, 17, 20, 1.0));
        if let Some(err) = player.and_then(|pl| pl.error.as_deref()) {
            p.text(
                err,
                &fonts.caption,
                px_rect(
                    ax0 + 12.0 * s,
                    y + 12.0 * s,
                    ax0 + w - 12.0 * s,
                    y + vh - 12.0 * s,
                ),
                pal.text_muted,
            );
        } else if player.is_none_or(|pl| pl.loading) {
            p.text("Loading media\u{2026}", &fonts.caption, vr, pal.text_muted);
        } else {
            video_rect = Some(vr);
        }
        y += vh + 10.0 * s;
    } else if let Some(meta) = audio {
        let art_sz = 92.0 * s;
        let art_rc = px_rect(ax0, y, ax0 + art_sz, y + art_sz);
        p.fill_round(art_rc, 8.0 * s, pal.card);
        if let Some((cw, ch, ref px)) = meta.cover {
            draw_cover(p, cw, ch, px, art_rc);
        } else {
            p.text("\u{E8D6}", &fonts.display, art_rc, pal.accent);
        }
        let tx = ax0 + art_sz + 12.0 * s;
        let tw = (ax0 + w - tx).max(40.0 * s);
        p.text_raw(
            &meta.title,
            &fonts.header,
            px_rect(tx, y + 4.0 * s, tx + tw, y + 26.0 * s),
            pal.text,
        );
        if !meta.artist.is_empty() {
            p.text_raw(
                &meta.artist,
                &fonts.body,
                px_rect(tx, y + 28.0 * s, tx + tw, y + 48.0 * s),
                pal.text_muted,
            );
        }
        if !meta.album.is_empty() {
            p.text_raw(
                &meta.album,
                &fonts.caption_left,
                px_rect(tx, y + 48.0 * s, tx + tw, y + 66.0 * s),
                pal.text_muted,
            );
        }
        let mut stats = Vec::new();
        if meta.duration_ms > 0 {
            stats.push(format_time_secs(meta.duration_ms as f64 / 1000.0));
        }
        if meta.bitrate_kbps > 0 {
            stats.push(format!("{} kbps", meta.bitrate_kbps));
        }
        if !stats.is_empty() {
            p.text_raw(
                &stats.join(" \u{2022} "),
                &fonts.caption_left,
                px_rect(tx, y + 68.0 * s, tx + tw, y + 88.0 * s),
                pal.text_muted,
            );
        }
        if let Some(err) = player.and_then(|pl| pl.error.as_deref()) {
            p.text(
                err,
                &fonts.caption_left,
                px_rect(ax0, y + art_sz + 4.0 * s, ax0 + w, y + art_sz + 24.0 * s),
                rgba(235, 110, 110, 1.0),
            );
            y += art_sz + 28.0 * s;
        } else {
            y += art_sz + 10.0 * s;
        }
    }

    // Transport control bar (Play/Pause, Seek bar, Timestamp, Mute + Volume).
    let bar_h = 66.0 * s;
    let bar = px_rect(ax0, y, ax0 + w, y + bar_h);
    p.fill_round(bar, 8.0 * s, pal.card);

    let (playing, pos, dur, muted, vol) = match player {
        Some(pl) => (pl.playing, pl.position, pl.duration, pl.muted, pl.volume),
        None => (false, 0.0, 0.0, true, 0.8),
    };
    let frac = if dur > 0.0 {
        (pos / dur).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };

    // Seek bar
    let track_x0 = ax0 + 12.0 * s;
    let track_x1 = ax0 + w - 12.0 * s;
    let track_y = y + 12.0 * s;
    let hit_seek = px_rect(track_x0, y + 4.0 * s, track_x1, y + 24.0 * s);
    ui.hits.push((hit_seek, PreviewAction::MediaSeekFrac(0.0)));
    p.fill_round(
        px_rect(track_x0, track_y, track_x1, track_y + 4.0 * s),
        2.0 * s,
        pal.divider,
    );
    let fill_x = track_x0 + (track_x1 - track_x0) * frac;
    p.fill_round(
        px_rect(track_x0, track_y, fill_x.max(track_x0), track_y + 4.0 * s),
        2.0 * s,
        pal.accent,
    );
    p.fill_round(
        px_rect(
            fill_x - 5.0 * s,
            track_y - 3.0 * s,
            fill_x + 5.0 * s,
            track_y + 7.0 * s,
        ),
        5.0 * s,
        pal.accent,
    );

    // Row 2: Play/Pause, time, mute, volume
    let row_y = y + 28.0 * s;
    let btn_sz = 28.0 * s;
    let play_rc = px_rect(
        ax0 + 10.0 * s,
        row_y,
        ax0 + 10.0 * s + btn_sz,
        row_y + btn_sz,
    );
    let hot_play = ui.hot == Some(PreviewAction::MediaPlayPause);
    p.fill_round(
        play_rc,
        6.0 * s,
        if hot_play { pal.card_hover } else { pal.base },
    );
    p.text(
        if playing { "\u{E769}" } else { "\u{E768}" },
        &fonts.icons,
        play_rc,
        pal.text,
    );
    ui.hits.push((play_rc, PreviewAction::MediaPlayPause));

    let time_str = format!("{} / {}", format_time_secs(pos), format_time_secs(dur));
    p.text_raw(
        &time_str,
        &fonts.caption_left,
        px_rect(
            play_rc.right + 8.0 * s,
            row_y + 4.0 * s,
            track_x1 - 92.0 * s,
            row_y + btn_sz,
        ),
        pal.text_muted,
    );

    let mute_rc = px_rect(
        track_x1 - 86.0 * s,
        row_y,
        track_x1 - 58.0 * s,
        row_y + btn_sz,
    );
    let hot_mute = ui.hot == Some(PreviewAction::MediaMute);
    if hot_mute {
        p.fill_round(mute_rc, 6.0 * s, pal.card_hover);
    }
    p.text(
        if muted { "\u{E74F}" } else { "\u{E767}" },
        &fonts.icons,
        mute_rc,
        pal.text,
    );
    ui.hits.push((mute_rc, PreviewAction::MediaMute));

    let vx0 = track_x1 - 54.0 * s;
    let vx1 = track_x1;
    let vy = row_y + 12.0 * s;
    let v_hit = px_rect(vx0, row_y + 2.0 * s, vx1, row_y + btn_sz - 2.0 * s);
    ui.hits.push((v_hit, PreviewAction::MediaVolFrac(0.0)));
    p.fill_round(px_rect(vx0, vy, vx1, vy + 4.0 * s), 2.0 * s, pal.divider);
    let v_fill = vx0 + (vx1 - vx0) * if muted { 0.0 } else { vol };
    p.fill_round(px_rect(vx0, vy, v_fill, vy + 4.0 * s), 2.0 * s, pal.accent);

    y += bar_h + 6.0 * s;
    let hint_color: Color = pal.text_muted;
    p.text(
        "Space: Play/Pause \u{2022} \u{2190}/\u{2192}: \u{00B1}5s",
        &fonts.caption_left,
        px_rect(ax0, y, ax0 + w, y + 18.0 * s),
        hint_color,
    );
    (video_rect, y + 22.0 * s)
}

fn draw_cover(p: &mut Painter, width: u32, height: u32, pixels: &[u8], dest: RectF) {
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
        colorContext: std::mem::ManuallyDrop::new(None),
    };
    let size = D2D_SIZE_U { width, height };
    // SAFETY: `pixels` holds `width * height * 4` bytes on this live D2D context.
    if let Ok(bmp) = unsafe {
        p.dc.CreateBitmap(
            size,
            Some(pixels.as_ptr().cast()),
            width * 4,
            &raw const props,
        )
    } {
        // SAFETY: `bmp` and `dest` are valid locals.
        unsafe {
            p.dc.DrawBitmap(
                &bmp,
                Some(&raw const dest),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        }
    }
}
