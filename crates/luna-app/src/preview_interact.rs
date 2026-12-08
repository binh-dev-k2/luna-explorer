//! Shared interactive preview action execution (Media, Font, Hex, SHA-256, VirusTotal, ZIP, Links)
//! used identically by both Preview Pane and Quick Preview.

use std::ffi::c_void;
use std::sync::mpsc::channel;

use luna_core::path::to_wide_z;
use luna_core::preview::Preview;
use luna_core::preview_hex::{
    parse_offset, read_hex_window, selection_as_hex, selection_as_text, HEX_COLS,
};
use luna_core::preview_sign::{compute_sha256, virustotal_hash_url};
use luna_core::preview_zip::preview_zip_entry;
use luna_core::CancelToken;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL};

use crate::preview_media_ctl::MediaPlayer;
use crate::preview_ui_state::{PreviewAction, PreviewUiState, ShaMsg, ShaState};

/// Outcome flags returned after executing a [`PreviewAction`].
pub struct ActionOutcome {
    pub dirty: bool,
    pub reload_hex: bool,
}

/// Polls background SHA-256 and ZIP entry extraction channels; returns `true` when UI changed.
pub fn poll_background(ui: &mut PreviewUiState) -> bool {
    let mut dirty = false;
    let mut sha_done = false;
    if let Some(rx) = &ui.sha_rx {
        while let Ok(msg) = rx.try_recv() {
            match msg {
                ShaMsg::Progress { gen, done, total } if gen == ui.sha_gen => {
                    ui.sha_state = ShaState::Running { done, total };
                    dirty = true;
                }
                ShaMsg::Done { gen, hash } if gen == ui.sha_gen => {
                    ui.sha_state = hash.map_or(ShaState::Failed, ShaState::Done);
                    ui.sha_cancel = None;
                    sha_done = true;
                    dirty = true;
                }
                _ => {}
            }
        }
    }
    if sha_done {
        ui.sha_rx = None;
    }
    let mut zip_done = false;
    if let Some(rx) = &ui.zip_rx {
        while let Ok((gen, entry, inner)) = rx.try_recv() {
            if gen == ui.zip_gen {
                ui.zip_selected = Some(entry);
                ui.zip_inner = Some(inner);
                zip_done = true;
                dirty = true;
            }
        }
    }
    if zip_done {
        ui.zip_rx = None;
    }
    dirty
}

/// Executes an action hit inside the preview area (`x, y` in preview surface coordinates).
pub fn execute_action(
    hwnd: HWND,
    notify_msg: u32,
    ui: &mut PreviewUiState,
    preview: &Preview,
    player: Option<&mut MediaPlayer>,
    action: &PreviewAction,
    click_x: f32,
) -> ActionOutcome {
    let mut out = ActionOutcome {
        dirty: false,
        reload_hex: false,
    };
    match action {
        PreviewAction::ToggleHex => {
            ui.force_hex = !ui.force_hex;
            ui.reset_for_new_file(true);
            out.reload_hex = true;
            out.dirty = true;
        }
        PreviewAction::MediaPlayPause => {
            if let Some(pl) = player {
                pl.toggle_play();
                out.dirty = true;
            }
        }
        PreviewAction::MediaMute => {
            if let Some(pl) = player {
                pl.toggle_mute();
                out.dirty = true;
            }
        }
        PreviewAction::MediaSeekFrac(_) => {
            ui.seeking = true;
            apply_bar_drag(ui, player, true, click_x);
            out.dirty = true;
        }
        PreviewAction::MediaVolFrac(_) => {
            ui.vol_dragging = true;
            apply_bar_drag(ui, player, false, click_x);
            out.dirty = true;
        }
        PreviewAction::FontPrevFace => {
            if let Preview::Font(fp) = preview {
                if !fp.faces.is_empty() {
                    ui.font_face_idx = if ui.font_face_idx == 0 {
                        fp.faces.len() - 1
                    } else {
                        ui.font_face_idx - 1
                    };
                    out.dirty = true;
                }
            }
        }
        PreviewAction::FontNextFace => {
            if let Preview::Font(fp) = preview {
                if !fp.faces.is_empty() {
                    ui.font_face_idx = (ui.font_face_idx + 1) % fp.faces.len();
                    out.dirty = true;
                }
            }
        }
        PreviewAction::HexJumpFocus => {
            ui.hex_editing = true;
            out.dirty = true;
        }
        PreviewAction::HexPrevPage | PreviewAction::HexNextPage => {
            if let Preview::Hex(hp) = preview {
                let delta = if matches!(action, PreviewAction::HexPrevPage) {
                    -(16 * HEX_COLS as i64)
                } else {
                    16 * HEX_COLS as i64
                };
                step_hex_window(ui, &hp.path, hp.file_size, delta);
                out.dirty = true;
            }
        }
        PreviewAction::HexSelectRow(row) => {
            ui.hex_sel_row = Some(*row);
            ui.hex_editing = false;
            out.dirty = true;
        }
        PreviewAction::HexCopyHex | PreviewAction::HexCopyText => {
            if let Preview::Hex(hp) = preview {
                let bytes = active_hex_slice(ui, hp);
                let text = if matches!(action, PreviewAction::HexCopyHex) {
                    selection_as_hex(bytes)
                } else {
                    selection_as_text(bytes)
                };
                if !text.is_empty() {
                    let _ = luna_core::clipboard::set_text(hwnd, &text);
                }
            }
        }
        PreviewAction::SignComputeSha => {
            if let Preview::Signed(sig) = preview {
                spawn_sha256(hwnd, notify_msg, ui, sig.path.clone());
                out.dirty = true;
            }
        }
        PreviewAction::SignCancelSha => {
            if let Some(c) = ui.sha_cancel.take() {
                c.cancel();
            }
            ui.sha_state = ShaState::Idle;
            ui.sha_rx = None;
            out.dirty = true;
        }
        PreviewAction::SignLookupVt(hash) => {
            open_url_browser(&virustotal_hash_url(hash));
        }
        PreviewAction::ZipSelectEntry(entry) => {
            if let Preview::Zip(zp) = preview {
                spawn_zip_entry(hwnd, notify_msg, ui, zp.path.clone(), entry.clone());
                out.dirty = true;
            }
        }
        PreviewAction::MdOpenLink(url) => {
            if url.starts_with("http://") || url.starts_with("https://") {
                open_url_browser(url);
            }
        }
    }
    out
}

pub fn apply_bar_drag(
    ui: &PreviewUiState,
    player: Option<&mut MediaPlayer>,
    is_seek: bool,
    x: f32,
) {
    let Some(pl) = player else { return };
    let target = ui.hits.iter().find(|(_, a)| {
        if is_seek {
            matches!(a, PreviewAction::MediaSeekFrac(_))
        } else {
            matches!(a, PreviewAction::MediaVolFrac(_))
        }
    });
    let Some((rc, _)) = target else { return };
    let frac = ((x - rc.left) / (rc.right - rc.left).max(1.0)).clamp(0.0, 1.0);
    if is_seek {
        pl.seek(f64::from(frac) * pl.duration);
    } else {
        pl.set_volume(frac);
    }
}

pub fn step_hex_window(ui: &mut PreviewUiState, path: &str, file_size: u64, delta: i64) {
    let next = if delta < 0 {
        ui.hex_window_start.saturating_sub((-delta) as u64)
    } else {
        ui.hex_window_start
            .saturating_add(delta as u64)
            .min(file_size.saturating_sub(HEX_COLS as u64))
    };
    let aligned = (next / HEX_COLS as u64) * HEX_COLS as u64;
    if let Some(bytes) = read_hex_window(path, aligned, 64) {
        ui.hex_window_start = aligned;
        ui.hex_bytes = bytes;
        ui.hex_sel_row = None;
        ui.hex_offset_input = format!("0x{aligned:X}");
    }
}

pub fn apply_hex_char(ui: &mut PreviewUiState, ch: char, path: &str, file_size: u64) -> bool {
    if !ui.hex_editing {
        return false;
    }
    match ch {
        '\r' | '\n' => {
            ui.hex_editing = false;
            if let Some(off) = parse_offset(&ui.hex_offset_input) {
                let target =
                    (off.min(file_size.saturating_sub(1)) / HEX_COLS as u64) * HEX_COLS as u64;
                if let Some(bytes) = read_hex_window(path, target, 64) {
                    ui.hex_window_start = target;
                    ui.hex_bytes = bytes;
                    ui.hex_sel_row = Some(0);
                    ui.hex_offset_input = format!("0x{target:X}");
                }
            }
            true
        }
        '\x08' => {
            ui.hex_offset_input.pop();
            true
        }
        '\x1b' => {
            ui.hex_editing = false;
            true
        }
        c if c.is_ascii_hexdigit() || matches!(c, 'x' | 'X' | 'h' | 'H') => {
            if ui.hex_offset_input.len() < 16 {
                ui.hex_offset_input.push(c);
            }
            true
        }
        _ => false,
    }
}

fn active_hex_slice<'a>(
    ui: &'a PreviewUiState,
    hp: &'a luna_core::preview_hex::HexPreview,
) -> &'a [u8] {
    let bytes = if !ui.hex_bytes.is_empty() {
        ui.hex_bytes.as_slice()
    } else {
        hp.bytes.as_slice()
    };
    if let Some(row) = ui.hex_sel_row {
        let s = row * HEX_COLS;
        if s < bytes.len() {
            return &bytes[s..(s + HEX_COLS).min(bytes.len())];
        }
    }
    &bytes[..bytes.len().min(256)]
}

fn spawn_sha256(hwnd: HWND, msg: u32, ui: &mut PreviewUiState, path: String) {
    if let Some(old) = ui.sha_cancel.take() {
        old.cancel();
    }
    let token = CancelToken::default();
    ui.sha_cancel = Some(token.clone());
    ui.sha_gen = ui.sha_gen.wrapping_add(1);
    ui.sha_state = ShaState::Running { done: 0, total: 1 };
    let gen = ui.sha_gen;
    let (tx, rx) = channel();
    ui.sha_rx = Some(rx);
    let hraw = hwnd.0 as usize;
    std::thread::spawn(move || {
        let mut last = std::time::Instant::now();
        let res = compute_sha256(&path, &token, |done, total| {
            if last.elapsed().as_millis() >= 100 {
                last = std::time::Instant::now();
                let _ = tx.send(ShaMsg::Progress { gen, done, total });
                // SAFETY: Notifies owner window of background SHA-256 progress.
                let _ = unsafe {
                    PostMessageW(Some(HWND(hraw as *mut c_void)), msg, WPARAM(0), LPARAM(0))
                };
            }
        });
        let _ = tx.send(ShaMsg::Done { gen, hash: res });
        // SAFETY: Notifies owner window of SHA-256 completion.
        let _ = unsafe { PostMessageW(Some(HWND(hraw as *mut c_void)), msg, WPARAM(0), LPARAM(0)) };
    });
}

fn spawn_zip_entry(hwnd: HWND, msg: u32, ui: &mut PreviewUiState, zip: String, entry: String) {
    ui.zip_gen = ui.zip_gen.wrapping_add(1);
    let gen = ui.zip_gen;
    let (tx, rx) = channel();
    ui.zip_rx = Some(rx);
    let hraw = hwnd.0 as usize;
    std::thread::spawn(move || {
        // SAFETY: Worker owns COM STA for WIC in-memory image decoding inside ZIP entries.
        let init = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let inner = preview_zip_entry(&zip, &entry, 720);
        if init.is_ok() {
            // SAFETY: Balances CoInitializeEx above.
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
        if tx.send((gen, entry, inner)).is_ok() {
            // SAFETY: Notifies owner window that extracted entry is ready.
            let _ =
                unsafe { PostMessageW(Some(HWND(hraw as *mut c_void)), msg, WPARAM(0), LPARAM(0)) };
        }
    });
}

fn open_url_browser(url: &str) {
    let w = to_wide_z(url);
    // SAFETY: User-initiated ShellExecuteW open of an https:// URL in the default browser.
    unsafe {
        let _ = ShellExecuteW(
            None,
            windows::core::w!("open"),
            PCWSTR(w.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}
