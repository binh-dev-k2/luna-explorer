//! Asynchronous COM PreviewHandler activation and background `load_rich` worker for Quick Preview.

use std::ffi::c_void;
use std::os::windows::fs::MetadataExt;
use std::sync::mpsc::Sender;

use luna_core::preview::{self, Preview};
use luna_core::preview_handler::Previewer;
use luna_core::FileEntry;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, SetTimer};

use super::{
    accept_loaded, accept_open, paint, render_current, stop_media, LoadedPayload, PendingOpen,
    MEDIA_TIMER_ID, STATE, WM_QL_LOADED,
};
use crate::preview_interact::poll_background;
use crate::preview_media_ctl::MediaPlayer;

pub(super) fn open_pending(hwnd: HWND) {
    let job = STATE.with(|s| {
        let mut st = s.borrow_mut();
        let st = st.as_mut()?;
        let pending = st.pending.take()?;
        accept_open(st.gen, pending.gen).then(|| (pending, st.tx.clone()))
    });
    let Some((p, tx)) = job else { return };
    let opts = crate::display::opts();
    let previewer = if should_try_com(&p, &opts) {
        let hex_ext = if p.ext.eq_ignore_ascii_case("ai")
            && luna_core::preview_psd::is_ai_pdf_file(&p.path)
        {
            "pdf"
        } else {
            p.ext.as_str()
        };
        Previewer::open(&p.path, hex_ext, hwnd, paint::client(hwnd)).ok()
    } else {
        None
    };
    // SAFETY: Checking whether our window was destroyed while COM pumped messages in `open`.
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        drop(previewer);
        return;
    }
    let (applied, stale, spawn_fb, reclaim_focus) = STATE.with(|s| {
        let mut st = s.borrow_mut();
        let Some(st) = st.as_mut().filter(|st| accept_open(st.gen, p.gen)) else {
            return (false, previewer, false, false);
        };
        st.opening = false;
        let has_handler = previewer.is_some();
        let old = std::mem::replace(&mut st.previewer, previewer);
        st.loading = !has_handler;
        (true, old, !has_handler, !has_handler)
    });
    drop(stale);
    if !applied {
        return;
    }
    if spawn_fb {
        spawn_fallback(p, tx, hwnd);
    }
    if reclaim_focus {
        // SAFETY: Reclaiming keyboard focus for our Quick Preview window after failed handler open.
        unsafe {
            if GetActiveWindow() == hwnd {
                let _ = SetFocus(Some(hwnd));
            }
        }
    }
    render_current();
}

fn should_try_com(p: &PendingOpen, opts: &crate::display::Display) -> bool {
    if p.is_dir
        || p.force_hex
        || luna_core::motw::is_blocked_internet_pdf(&p.path, opts.pdf_internet_thumbs)
    {
        return false;
    }
    let ext = p.ext.to_ascii_lowercase();
    let office = luna_core::preview_fmt::is_office_ext(&ext);
    let luna_owns = luna_core::preview_media::media_kind(&ext).is_some()
        || luna_core::preview_font::is_font_ext(&ext)
        || luna_core::preview_sign::is_sign_ext(&ext)
        || luna_core::preview_psd::is_psd_ext(&ext)
        || (luna_core::preview_zip::is_zip_preview_ext(&ext)
            && (!office || !opts.office_preview_handler))
        || (opts.preview_markdown && matches!(ext.as_str(), "md" | "markdown"))
        || (office && !opts.office_preview_handler);
    !luna_owns
}

fn build_entry(path: &str, title: &str, is_dir: bool) -> FileEntry {
    match std::fs::metadata(path) {
        Ok(m) => FileEntry {
            name: title.to_owned(),
            is_dir: m.is_dir(),
            size: m.len(),
            modified: m.last_write_time(),
            created: m.creation_time(),
            attrs: m.file_attributes(),
        },
        Err(_) => FileEntry {
            name: title.to_owned(),
            is_dir,
            size: 0,
            modified: 0,
            created: 0,
            attrs: 0,
        },
    }
}

pub(super) fn spawn_fallback(p: PendingOpen, tx: Sender<LoadedPayload>, hwnd: HWND) {
    let hwnd_raw = hwnd.0 as usize;
    let opts = crate::display::opts();
    let blocked_pdf = luna_core::motw::is_blocked_internet_pdf(&p.path, opts.pdf_internet_thumbs);
    let (pretty, markdown) = (opts.preview_pretty, opts.preview_markdown);
    std::thread::spawn(move || {
        let entry = build_entry(&p.path, &p.title, p.is_dir);
        let loaded = if blocked_pdf {
            Preview::Text(
                "Preview disabled for internet-downloaded PDF. Enable \"Internet PDF thumbnails\" in Files settings to allow."
                    .to_owned(),
            )
        } else if p.is_dir {
            Preview::None
        } else {
            // SAFETY: Worker owns its COM apartment for WIC/shell decoding.
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let loaded = preview::load_rich(&p.path, &p.ext, 1600, pretty, markdown, p.force_hex);
            if init.is_ok() {
                // SAFETY: Balances the successful CoInitializeEx above.
                unsafe { CoUninitialize() };
            }
            loaded
        };
        if tx
            .send(LoadedPayload {
                gen: p.gen,
                preview: loaded,
                entry: (!blocked_pdf).then_some(entry),
            })
            .is_ok()
        {
            // SAFETY: Posting to our own Quick Preview window from a worker thread.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd_raw as *mut c_void)),
                    WM_QL_LOADED,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    });
}

pub(super) fn on_loaded(hwnd: HWND) {
    let changed = STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return false;
        };
        let mut updated = poll_background(&mut st.ui);
        while let Ok(msg) = st.rx.try_recv() {
            if accept_loaded(st.gen, st.previewer.is_some(), msg.gen) {
                stop_media(st);
                let opts = crate::display::opts();
                if let (Some(ref r), Preview::Video { path }) = (&st.renderer, &msg.preview) {
                    let rc = paint::client(hwnd);
                    let vw = ((rc.right - rc.left) as f32 - 32.0 * r.scale).max(160.0) as u32;
                    let vh = ((vw as f32 * 9.0 / 16.0).clamp(160.0, 320.0)) as u32;
                    st.player = MediaPlayer::open(
                        &r.gpu,
                        Some(&r.video),
                        (vw, vh),
                        path,
                        true,
                        opts.preview_mute_video,
                        hwnd,
                        WM_QL_LOADED,
                    );
                } else if let (Some(ref r), Preview::Audio(meta)) = (&st.renderer, &msg.preview) {
                    st.player = MediaPlayer::open(
                        &r.gpu,
                        None,
                        (2, 2),
                        &meta.path,
                        false,
                        opts.preview_mute_video,
                        hwnd,
                        WM_QL_LOADED,
                    );
                }
                if st.player.is_some() {
                    // SAFETY: 33ms frame timer for DXGI swapchain video without full-window repaint.
                    unsafe { SetTimer(Some(hwnd), MEDIA_TIMER_ID, 33, None) };
                }
                st.fallback = msg.preview;
                st.entry = msg.entry;
                st.loading = false;
                updated = true;
            }
        }
        updated
    });
    if changed {
        render_current();
    }
}

pub(super) fn set_dragging(hwnd: HWND, dragging: bool) {
    STATE.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            st.in_sizemove = dragging;
        }
    });
    if !dragging {
        sync_monitor(hwnd, false);
    }
}

pub(super) fn sync_if_not_dragging(hwnd: HWND) {
    let dragging = STATE.with(|s| {
        s.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|st| st.in_sizemove))
            .unwrap_or(false)
    });
    if !dragging {
        sync_monitor(hwnd, false);
    }
}

pub(super) fn sync_monitor(hwnd: HWND, display_changed: bool) {
    let mon = luna_render::monitor_for_window(hwnd);
    let mon_raw = mon.0 as isize;
    let next_luid = luna_render::adapter_luid_for_monitor(mon);
    let need_render = STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return false;
        };
        let Some(ref r) = st.renderer else {
            return false;
        };
        if !display_changed && mon_raw == st.gpu_monitor && !r.gpu.is_lost() {
            return false;
        }
        if next_luid.is_none_or(|l| l == r.gpu.adapter_luid) && !r.gpu.is_lost() {
            st.gpu_monitor = mon_raw;
            return false;
        }
        let media_resume = st
            .player
            .as_ref()
            .map(|p| (p.position, p.playing, p.volume, p.muted));
        stop_media(st);
        st.ui.md_images.clear();
        if let Some(old) = st.renderer.take() {
            old.release();
        }
        match paint::QlRenderer::new(hwnd) {
            Ok(r) => {
                st.renderer = Some(r);
                st.gpu_monitor = mon_raw;
                if let (Some(ref r), Some((pos, want_play, vol, muted))) =
                    (&st.renderer, media_resume)
                {
                    let opts = crate::display::opts();
                    let rc = paint::client(hwnd);
                    let vw = ((rc.right - rc.left) as f32 - 32.0 * r.scale).max(160.0) as u32;
                    let vh = ((vw as f32 * 9.0 / 16.0).clamp(160.0, 320.0)) as u32;
                    let mut opened = match &st.fallback {
                        Preview::Video { path } => MediaPlayer::open(
                            &r.gpu,
                            Some(&r.video),
                            (vw, vh),
                            path,
                            true,
                            opts.preview_mute_video,
                            hwnd,
                            WM_QL_LOADED,
                        ),
                        Preview::Audio(meta) => MediaPlayer::open(
                            &r.gpu,
                            None,
                            (2, 2),
                            &meta.path,
                            false,
                            opts.preview_mute_video,
                            hwnd,
                            WM_QL_LOADED,
                        ),
                        _ => None,
                    };
                    if let Some(ref mut pl) = opened {
                        pl.set_resume(pos, want_play, vol, muted);
                        // SAFETY: Re-arms 33ms media frame timer on Quick Preview window.
                        unsafe { SetTimer(Some(hwnd), MEDIA_TIMER_ID, 33, None) };
                    }
                    st.player = opened;
                }
                true
            }
            Err(e) => {
                crate::perf::log_note(&format!(
                    "[perf] quicklook_gpu_recreate_failed monitor=0x{:x} err={e}",
                    mon_raw as usize
                ));
                false
            }
        }
    });
    if need_render {
        render_current();
    }
}
