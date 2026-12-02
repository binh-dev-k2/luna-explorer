//! Intercepts `Esc` while Quick Preview (including out-of-process preview handlers like
//! Edge WebView2 PDF) has focus, so `Esc` always closes Quick Preview reliably.

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetAncestor, GetForegroundWindow, GetWindow, IsChild, IsWindow,
    IsWindowVisible, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, GA_ROOT, GW_OWNER,
    HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, WH_KEYBOARD_LL, WM_CLOSE, WM_KEYDOWN,
};

static QL_HWND: AtomicUsize = AtomicUsize::new(0);
static ESC_HOOK: AtomicIsize = AtomicIsize::new(0);

fn ql_hwnd() -> HWND {
    HWND(QL_HWND.load(Ordering::Acquire) as *mut c_void)
}

fn should_intercept_key(msg: u32, vk: u32, in_preview_tree: bool) -> bool {
    msg == WM_KEYDOWN && vk == u32::from(VK_ESCAPE.0) && in_preview_tree
}

fn belongs_to_preview(ql: HWND, target: HWND) -> bool {
    if ql.is_invalid() || target.is_invalid() {
        return false;
    }
    // SAFETY: Read-only window hierarchy checks on live Win32 HWNDs.
    unsafe {
        if !IsWindow(Some(ql)).as_bool() || !IsWindowVisible(ql).as_bool() {
            return false;
        }
        target == ql
            || IsChild(ql, target).as_bool()
            || GetAncestor(target, GA_ROOT) == ql
            || GetWindow(target, GW_OWNER)
                .is_ok_and(|owner| owner == ql || IsChild(ql, owner).as_bool())
    }
}

fn modifier_down() -> bool {
    // SAFETY: Reads synchronous async modifier bit (MSB) for Ctrl/Alt.
    unsafe {
        (GetAsyncKeyState(i32::from(VK_CONTROL.0)) as u16 & 0x8000) != 0
            || (GetAsyncKeyState(i32::from(VK_MENU.0)) as u16 & 0x8000) != 0
    }
}

extern "system" fn esc_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam.0 != 0 {
        // SAFETY: Windows guarantees `lparam` points to a valid `KBDLLHOOKSTRUCT` for `HC_ACTION`.
        let vk = unsafe { (*(lparam.0 as *const KBDLLHOOKSTRUCT)).vkCode };
        let ql = ql_hwnd();
        // SAFETY: `GetForegroundWindow` returns the current foreground top-level window.
        let fg = unsafe { GetForegroundWindow() };
        if should_intercept_key(wparam.0 as u32, vk, belongs_to_preview(ql, fg)) && !modifier_down()
        {
            // SAFETY: Posting `WM_CLOSE` to our Quick Preview window closes it cleanly.
            let _ = unsafe { PostMessageW(Some(ql), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            return LRESULT(1);
        }
    }
    // SAFETY: Passes unprocessed hook events to the next hook in chain.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Installs pre-dispatch and low-level `Esc` hooks scoped strictly to `hwnd`'s lifetime.
pub(super) fn attach(hwnd: HWND) {
    QL_HWND.store(hwnd.0 as usize, Ordering::Release);
    if ESC_HOOK.load(Ordering::Acquire) == 0 {
        // SAFETY: Installs a UI-thread-pumped `WH_KEYBOARD_LL` hook; removed in `detach()`.
        if let Ok(hook) = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(esc_ll_proc), None, 0) } {
            ESC_HOOK.store(hook.0 as isize, Ordering::Release);
        }
    }
    luna_ui::host::set_pre_dispatch_hook(Some(Box::new(|msg| {
        let ql = ql_hwnd();
        if should_intercept_key(
            msg.message,
            u32::from(msg.wParam.0 as u16),
            belongs_to_preview(ql, msg.hwnd),
        ) {
            // SAFETY: Posting `WM_CLOSE` to our Quick Preview window before child dispatch.
            let _ = unsafe { PostMessageW(Some(ql), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            return true;
        }
        false
    })));
}

/// Removes Quick Preview `Esc` hooks so closed state uses 0% background hook overhead.
pub(super) fn detach() {
    QL_HWND.store(0, Ordering::Release);
    luna_ui::host::set_pre_dispatch_hook(None);
    let raw = ESC_HOOK.swap(0, Ordering::AcqRel);
    if raw != 0 {
        // SAFETY: Balances `SetWindowsHookExW` in `attach()`.
        let _ = unsafe { UnhookWindowsHookEx(HHOOK(raw as *mut c_void)) };
    }
}

#[cfg(test)]
mod tests {
    use super::should_intercept_key;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_SPACE};
    use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_SYSKEYDOWN};

    #[test]
    fn intercepts_plain_esc_keydown_inside_preview_only() {
        let esc = u32::from(VK_ESCAPE.0);
        let space = u32::from(VK_SPACE.0);
        assert!(should_intercept_key(WM_KEYDOWN, esc, true));
        assert!(!should_intercept_key(WM_KEYDOWN, esc, false));
        assert!(!should_intercept_key(WM_KEYDOWN, space, true));
        assert!(!should_intercept_key(WM_SYSKEYDOWN, esc, true));
    }
}
