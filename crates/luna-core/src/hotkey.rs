//! Shared global hotkey parsing, validation, conflict probing, and Win32 registration.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VIRTUAL_KEY, VK_CONTROL, VK_F1, VK_F12, VK_LCONTROL,
    VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

#[allow(dead_code)]
pub const DEFAULT_HOTKEY: &str = "Win+Alt+E";
pub const HOTKEY_SETTING_KEY: &str = "launcher_hotkey";
pub const GLOBAL_HOTKEY_KEY: &str = "launcher_global_hotkey";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotkeySpec {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u32,
}

impl Default for HotkeySpec {
    fn default() -> Self {
        Self {
            ctrl: false,
            alt: true,
            shift: false,
            win: true,
            vk: u32::from(b'E'),
        }
    }
}

pub fn is_modifier_vk(vk: u16) -> bool {
    vk == VK_CONTROL.0
        || vk == VK_LCONTROL.0
        || vk == VK_RCONTROL.0
        || vk == VK_SHIFT.0
        || vk == VK_LSHIFT.0
        || vk == VK_RSHIFT.0
        || vk == VK_MENU.0
        || vk == VK_LMENU.0
        || vk == VK_RMENU.0
        || vk == VK_LWIN.0
        || vk == VK_RWIN.0
}

fn vk_to_name(vk: u32) -> Option<String> {
    if (u32::from(b'A')..=u32::from(b'Z')).contains(&vk)
        || (u32::from(b'0')..=u32::from(b'9')).contains(&vk)
    {
        return Some(char::from(vk as u8).to_string());
    }
    if (u32::from(VK_F1.0)..=u32::from(VK_F12.0)).contains(&vk) {
        return Some(format!("F{}", vk - u32::from(VK_F1.0) + 1));
    }
    match vk {
        0x20 => Some("Space".into()),
        0x0D => Some("Enter".into()),
        0x09 => Some("Tab".into()),
        0xC0 => Some("`".into()),
        _ => None,
    }
}

fn name_to_vk(token: &str) -> Option<u32> {
    let up = token.trim().to_ascii_uppercase();
    if up.len() == 1 {
        let ch = up.as_bytes()[0];
        if ch.is_ascii_alphanumeric() {
            return Some(u32::from(ch));
        }
        if ch == b'`' {
            return Some(0xC0);
        }
    }
    if let Some(num) = up.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=12).contains(&num) {
            return Some(u32::from(VK_F1.0) + num - 1);
        }
    }
    match up.as_str() {
        "SPACE" => Some(0x20),
        "ENTER" | "RETURN" => Some(0x0D),
        "TAB" => Some(0x09),
        _ => None,
    }
}

impl HotkeySpec {
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let mut spec = Self {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            vk: 0,
        };
        for raw in text.split('+') {
            let tok = raw.trim();
            if tok.is_empty() {
                return Err("Empty key in hotkey");
            }
            match tok.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => spec.ctrl = true,
                "alt" => spec.alt = true,
                "shift" => spec.shift = true,
                "win" | "super" => spec.win = true,
                _ => {
                    if spec.vk != 0 {
                        return Err("Only one non-modifier key allowed");
                    }
                    spec.vk = name_to_vk(tok).ok_or("Unsupported key")?;
                }
            }
        }
        if !(spec.ctrl || spec.alt || spec.win) {
            return Err("Include Ctrl, Alt, or Win");
        }
        if spec.vk == 0 {
            return Err("Missing trigger key");
        }
        Ok(spec)
    }

    #[allow(dead_code)]
    pub fn format(self) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.win {
            parts.push("Win".to_owned());
        }
        if self.ctrl {
            parts.push("Ctrl".to_owned());
        }
        if self.alt {
            parts.push("Alt".to_owned());
        }
        if self.shift {
            parts.push("Shift".to_owned());
        }
        if let Some(name) = vk_to_name(self.vk) {
            parts.push(name);
        }
        parts.join("+")
    }

    /// Rejects bare `Shift` and single-modifier Windows/system shortcuts so users cannot lock out copy/paste/Alt+Tab/Win+E.
    pub fn validate_safe(self) -> Result<(), &'static str> {
        if !(self.ctrl || self.alt || self.win) {
            return Err("Include Ctrl, Alt, or Win");
        }
        if vk_to_name(self.vk).is_none() || is_modifier_vk(self.vk as u16) {
            return Err("Unsupported trigger key");
        }
        let only_ctrl = self.ctrl && !self.alt && !self.shift && !self.win;
        let only_alt = self.alt && !self.ctrl && !self.shift && !self.win;
        let only_win = self.win && !self.ctrl && !self.alt && !self.shift;
        if only_ctrl
            && matches!(
                self.vk as u8,
                b'C' | b'V' | b'X' | b'Z' | b'Y' | b'A' | b'S' | b'F' | b'N' | b'W' | b'T'
            )
        {
            return Err("Reserved standard Ctrl shortcut");
        }
        if only_alt && matches!(self.vk, 0x09 | 0x20 | 0x73) {
            return Err("Reserved Windows Alt shortcut");
        }
        if only_win && (matches!(self.vk as u8, b'E' | b'D' | b'L' | b'R') || self.vk == 0x09) {
            return Err("Reserved Windows Win shortcut");
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub fn warning(self) -> Option<&'static str> {
        (self.ctrl && !self.alt && !self.shift && !self.win && self.vk == 0x20)
            .then_some("Ctrl+Space may conflict with IME input switching")
    }

    pub fn modifiers(self) -> HOT_KEY_MODIFIERS {
        let mut m = MOD_NOREPEAT;
        if self.ctrl {
            m |= MOD_CONTROL;
        }
        if self.alt {
            m |= MOD_ALT;
        }
        if self.shift {
            m |= MOD_SHIFT;
        }
        if self.win {
            m |= MOD_WIN;
        }
        m
    }
}

pub fn load_config() -> (bool, HotkeySpec) {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return (true, HotkeySpec::default());
    };
    let path = std::path::PathBuf::from(local)
        .join("Luna")
        .join("settings.ini");
    let Ok(text) = std::fs::read_to_string(path) else {
        return (true, HotkeySpec::default());
    };
    let mut enabled = true;
    let mut spec = HotkeySpec::default();
    for raw in text.lines() {
        if let Some((k, v)) = raw.trim().split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            if k == GLOBAL_HOTKEY_KEY {
                enabled = v != "0";
            } else if k == HOTKEY_SETTING_KEY {
                if let Ok(parsed) = HotkeySpec::parse(v) {
                    if parsed.validate_safe().is_ok() {
                        spec = parsed;
                    }
                }
            }
        }
    }
    (enabled, spec)
}

#[allow(dead_code)]
pub fn notify_resident_reload(wm_reload: u32) {
    // SAFETY: Finds our own resident daemon window by static class name and posts reload notification.
    if let Ok(resident) = unsafe { FindWindowW(w!("LunaLauncherResident"), PCWSTR::null()) } {
        if !resident.is_invalid() {
            let _ = unsafe { PostMessageW(Some(resident), wm_reload, WPARAM(0), LPARAM(0)) };
        }
    }
}

#[allow(dead_code)]
pub fn capture_hotkey(
    hwnd: HWND,
    probe_id: i32,
    vk: VIRTUAL_KEY,
    current_enabled: bool,
    current_spec: HotkeySpec,
) -> Result<HotkeySpec, &'static str> {
    if is_modifier_vk(vk.0) {
        return Err("");
    }
    // SAFETY: Reads synchronous modifier key state on the UI thread during hotkey recording.
    let (ctrl, alt, shift, win) = unsafe {
        (
            GetKeyState(i32::from(VK_CONTROL.0)) < 0,
            GetKeyState(i32::from(VK_MENU.0)) < 0,
            GetKeyState(i32::from(VK_SHIFT.0)) < 0,
            GetKeyState(i32::from(VK_LWIN.0)) < 0 || GetKeyState(i32::from(VK_RWIN.0)) < 0,
        )
    };
    let spec = HotkeySpec {
        ctrl,
        alt,
        shift,
        win,
        vk: u32::from(vk.0),
    };
    spec.validate_safe()?;
    let already_ours = current_enabled && spec == current_spec;
    if !(already_ours || probe_available(hwnd, probe_id, spec)) {
        return Err("Hotkey already used by another app");
    }
    Ok(spec)
}

pub fn unregister(hwnd: HWND, id: i32) {
    // SAFETY: Unregisters our own window hotkey id cleanly.
    let _ = unsafe { UnregisterHotKey(Some(hwnd), id) };
}

pub fn register(hwnd: HWND, id: i32, spec: HotkeySpec) -> bool {
    unregister(hwnd, id);
    // SAFETY: Registers `spec` on our own window handle; fails if held by another app.
    unsafe { RegisterHotKey(Some(hwnd), id, spec.modifiers(), spec.vk) }.is_ok()
}

#[allow(dead_code)]
pub fn probe_available(hwnd: HWND, id: i32, spec: HotkeySpec) -> bool {
    // SAFETY: Probes availability with a scratch id and immediately unregisters it.
    let ok = unsafe { RegisterHotKey(Some(hwnd), id, spec.modifiers(), spec.vk) }.is_ok();
    if ok {
        let _ = unsafe { UnregisterHotKey(Some(hwnd), id) };
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_formats_and_validates_hotkeys() {
        let def = HotkeySpec::parse("Win+Alt+E").unwrap();
        assert_eq!(def, HotkeySpec::default());
        assert_eq!(def.format(), "Win+Alt+E");
        assert!(def.validate_safe().is_ok());

        let space = HotkeySpec::parse("ctrl + shift + space").unwrap();
        assert_eq!(space.format(), "Ctrl+Shift+Space");
        assert!(space.validate_safe().is_ok());

        let fn_key = HotkeySpec::parse("Ctrl+Alt+F12").unwrap();
        assert_eq!(fn_key.format(), "Ctrl+Alt+F12");
        assert!(fn_key.validate_safe().is_ok());

        assert!(HotkeySpec::parse("").is_err());
        assert!(HotkeySpec::parse("E").is_err());
        assert!(HotkeySpec::parse("Shift+A").is_err());
        assert!(HotkeySpec::parse("Shift+Space").is_err());
        assert!(HotkeySpec::parse("Ctrl+Alt").is_err());
        assert!(HotkeySpec::parse("Ctrl+C")
            .unwrap()
            .validate_safe()
            .is_err());
        assert!(HotkeySpec::parse("Win+E").unwrap().validate_safe().is_err());
        assert!(HotkeySpec::parse("Alt+F4")
            .unwrap()
            .validate_safe()
            .is_err());

        let shift_only = HotkeySpec {
            ctrl: false,
            alt: false,
            shift: true,
            win: false,
            vk: u32::from(b'A'),
        };
        assert!(shift_only.validate_safe().is_err());

        let ctrl_space = HotkeySpec::parse("Ctrl+Space").unwrap();
        assert!(ctrl_space.validate_safe().is_ok());
        assert!(ctrl_space.warning().is_some());
        assert!(space.warning().is_none());
    }
}
