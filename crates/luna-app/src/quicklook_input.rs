//! Mouse, scroll, character, and keyboard event handlers for the Quick Preview window.

use super::{
    next_gen, paint, render_current, spawn_fallback, stop_media, PendingOpen, State,
    MEDIA_TIMER_ID, STATE, WM_QL_LOADED, WM_QL_NAV,
};
use crate::preview_interact::{apply_bar_drag, apply_hex_char, execute_action, step_hex_window};
use crate::preview_pane::close_hit;
use luna_core::preview::Preview;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, VK_BACK, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, PostMessageW, WM_KEYDOWN,
};

pub(super) fn pt_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

pub(super) fn on_timer(wparam: WPARAM) {
    if wparam.0 != MEDIA_TIMER_ID {
        return;
    }
    let dirty = STATE.with(|s| {
        s.borrow_mut()
            .as_mut()
            .and_then(|st| st.player.as_mut())
            .is_some_and(|p| p.tick())
    });
    if dirty {
        render_current();
    }
}

pub(super) fn on_click(hwnd: HWND, x: f32, y: f32) {
    let mut should_close = false;
    let mut reload_hex = false;
    let mut dirty = false;
    STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else { return };
        if st.previewer.is_some() {
            return;
        }
        let rc = paint::client(hwnd);
        let w = (rc.right - rc.left).max(1) as f32;
        let scale = st.renderer.as_ref().map_or(1.0, |r| r.scale);
        if close_hit(x, y, w, scale) {
            should_close = true;
            return;
        }
        if let Some(act) = st.ui.hit_test(x, y) {
            let res = execute_action(
                hwnd,
                WM_QL_LOADED,
                &mut st.ui,
                &st.fallback,
                st.player.as_mut(),
                &act,
                x,
            );
            reload_hex = res.reload_hex;
            dirty = res.dirty;
            if reload_hex {
                restart_hex_load(st, hwnd);
            }
            if st.ui.seeking || st.ui.vol_dragging {
                // SAFETY: Captures mouse cleanly while dragging scrub/volume bar.
                unsafe { SetCapture(hwnd) };
            }
        } else {
            st.ui.hex_editing = false;
            dirty = true;
        }
    });
    if should_close {
        // SAFETY: Destroying our own window when user clicked Close button.
        let _ = unsafe { DestroyWindow(hwnd) };
    } else if dirty || reload_hex {
        render_current();
    }
}

fn restart_hex_load(st: &mut State, hwnd: HWND) {
    st.gen = next_gen();
    st.loading = true;
    stop_media(st);
    let title = st
        .entry
        .as_ref()
        .map(|e| e.name.clone())
        .unwrap_or_default();
    let ext = std::path::Path::new(&st.shown_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_owned();
    let p = PendingOpen {
        gen: st.gen,
        path: st.shown_path.clone(),
        ext,
        title,
        is_dir: false,
        force_hex: st.ui.force_hex,
    };
    spawn_fallback(p, st.tx.clone(), hwnd);
}

pub(super) fn on_lbutton_up() {
    let released = STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return false;
        };
        let was = st.ui.seeking || st.ui.vol_dragging;
        st.ui.seeking = false;
        st.ui.vol_dragging = false;
        was
    });
    if released {
        // SAFETY: Matches SetCapture in on_click.
        let _ = unsafe { ReleaseCapture() };
        render_current();
    }
}

pub(super) fn on_move(hwnd: HWND, x: f32, y: f32) {
    let repaint = STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return false;
        };
        if st.previewer.is_some() {
            return false;
        }
        if st.ui.seeking || st.ui.vol_dragging {
            apply_bar_drag(&st.ui, st.player.as_mut(), st.ui.seeking, x);
            return true;
        }
        let rc = paint::client(hwnd);
        let w = (rc.right - rc.left).max(1) as f32;
        let scale = st.renderer.as_ref().map_or(1.0, |r| r.scale);
        let ch = close_hit(x, y, w, scale);
        let next = st.ui.hit_test(x, y);
        if ch != st.close_hot || next != st.ui.hot {
            st.close_hot = ch;
            st.ui.hot = next;
            return true;
        }
        false
    });
    if repaint {
        render_current();
    }
}

pub(super) fn on_wheel(wparam: WPARAM) {
    let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
    let dirty = STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return false;
        };
        if st.previewer.is_some() {
            return false;
        }
        if let Preview::Hex(ref hp) = st.fallback {
            let rows = -((f32::from(delta) / 120.0) * 4.0).round() as i64;
            step_hex_window(&mut st.ui, &hp.path, hp.file_size, rows * 16);
        } else {
            let scale = st.renderer.as_ref().map_or(1.0, |r| r.scale);
            let dy = -(f32::from(delta) / 120.0) * 48.0 * scale;
            st.ui.scroll_by(dy);
        }
        true
    });
    if dirty {
        render_current();
    }
}

pub(super) fn on_char(wparam: WPARAM) {
    let Some(ch) = char::from_u32(wparam.0 as u32) else {
        return;
    };
    let dirty = STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return false;
        };
        if let Preview::Hex(ref hp) = st.fallback {
            apply_hex_char(&mut st.ui, ch, &hp.path, hp.file_size)
        } else {
            false
        }
    });
    if dirty {
        render_current();
    }
}

pub(super) fn on_keydown(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let vk = wparam.0 as u16;
    if vk == VK_ESCAPE.0 {
        // SAFETY: Destroying our own window.
        let _ = unsafe { DestroyWindow(hwnd) };
        return LRESULT(0);
    }
    let consumed = STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return false;
        };
        if st.ui.hex_editing {
            if let Preview::Hex(ref hp) = st.fallback {
                let ch = if vk == VK_BACK.0 {
                    '\x08'
                } else if vk == VK_RETURN.0 {
                    '\r'
                } else {
                    return false;
                };
                return apply_hex_char(&mut st.ui, ch, &hp.path, hp.file_size);
            }
        }
        if let Some(ref mut pl) = st.player {
            if vk == VK_SPACE.0 {
                pl.toggle_play();
                return true;
            }
            if vk == VK_LEFT.0 {
                pl.seek_rel(-5.0);
                return true;
            }
            if vk == VK_RIGHT.0 {
                pl.seek_rel(5.0);
                return true;
            }
        }
        false
    });
    if consumed {
        render_current();
        return LRESULT(0);
    }
    let nav = match vk {
        _ if vk == VK_SPACE.0 => {
            // SAFETY: Closing Quick Preview on Space when not playing media.
            let _ = unsafe { DestroyWindow(hwnd) };
            return LRESULT(0);
        }
        _ if vk == VK_LEFT.0 || vk == VK_UP.0 => 0,
        _ if vk == VK_RIGHT.0 || vk == VK_DOWN.0 => 1,
        // SAFETY: Default handling for other keys.
        _ => return unsafe { DefWindowProcW(hwnd, WM_KEYDOWN, wparam, lparam) },
    };
    if let Some(main) = super::main_window() {
        // SAFETY: Posting to Luna's main window on the same thread.
        let _ = unsafe { PostMessageW(Some(main), WM_QL_NAV, WPARAM(nav), LPARAM(0)) };
    }
    LRESULT(0)
}
