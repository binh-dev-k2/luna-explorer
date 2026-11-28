//! Light/dark colour tokens in the spirit of Fluent 2 (Windows 11): neutral surfaces over Mica,
//! the user's Windows accent colour for selection and focus, and a mode that can follow the
//! system setting. All painting reads colours through [`palette`].

use std::cell::Cell;
use std::ffi::c_void;

use luna_render::{rgba, Color};
use windows::core::w;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Content background (list, home).
    pub base: Color,
    /// Toolbar and sidebar background.
    pub surface: Color,
    pub card: Color,
    pub card_hover: Color,
    pub row_alt: Color,
    pub hover: Color,
    pub selected: Color,
    /// Accent for focus marks, icons and progress (readable on `base`).
    pub accent: Color,
    pub text: Color,
    pub text_muted: Color,
    pub text_disabled: Color,
    pub header_bg: Color,
    pub divider: Color,
    pub track: Color,
    pub thumb: Color,
    pub danger: Color,
    pub overlay_bg: Color,
    pub transparent: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}

impl Mode {
    /// Cycle order for the toolbar toggle.
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System theme",
            Self::Light => "Light theme",
            Self::Dark => "Dark theme",
        }
    }
}

/// Luna's fallback accent when Windows does not report one.
const LUNA_ACCENT: Color = rgba(108, 99, 255, 1.0);

fn with_alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// Builds the token set for a mode and accent.
pub fn build(dark: bool, accent: Color) -> Palette {
    let white = rgba(255, 255, 255, 1.0);
    let black = rgba(0, 0, 0, 1.0);
    if dark {
        let accent_text = mix(accent, white, 0.35);
        Palette {
            base: rgba(30, 30, 32, 0.74),
            surface: rgba(36, 36, 38, 0.55),
            card: rgba(255, 255, 255, 0.055),
            card_hover: rgba(255, 255, 255, 0.09),
            row_alt: rgba(255, 255, 255, 0.02),
            hover: rgba(255, 255, 255, 0.06),
            selected: with_alpha(accent, 0.26),
            accent: accent_text,
            text: rgba(255, 255, 255, 0.95),
            text_muted: rgba(255, 255, 255, 0.62),
            text_disabled: rgba(255, 255, 255, 0.34),
            header_bg: rgba(255, 255, 255, 0.03),
            divider: rgba(255, 255, 255, 0.08),
            track: rgba(255, 255, 255, 0.10),
            thumb: rgba(255, 255, 255, 0.35),
            danger: rgba(255, 107, 107, 1.0),
            overlay_bg: rgba(24, 24, 26, 0.94),
            transparent: rgba(0, 0, 0, 0.0),
        }
    } else {
        let accent_text = mix(accent, black, 0.15);
        Palette {
            base: rgba(251, 251, 252, 0.82),
            surface: rgba(243, 243, 245, 0.66),
            card: rgba(0, 0, 0, 0.035),
            card_hover: rgba(0, 0, 0, 0.06),
            row_alt: rgba(0, 0, 0, 0.018),
            hover: rgba(0, 0, 0, 0.045),
            selected: with_alpha(accent, 0.18),
            accent: accent_text,
            text: rgba(26, 26, 28, 1.0),
            text_muted: rgba(0, 0, 0, 0.60),
            text_disabled: rgba(0, 0, 0, 0.32),
            header_bg: rgba(0, 0, 0, 0.025),
            divider: rgba(0, 0, 0, 0.08),
            track: rgba(0, 0, 0, 0.08),
            thumb: rgba(0, 0, 0, 0.30),
            danger: rgba(196, 43, 28, 1.0),
            overlay_bg: rgba(255, 255, 255, 0.96),
            transparent: rgba(0, 0, 0, 0.0),
        }
    }
}

thread_local! {
    static MODE: Cell<Mode> = const { Cell::new(Mode::System) };
    static CURRENT: Cell<Palette> = Cell::new(build(true, LUNA_ACCENT));
}

/// Current colours (cheap copy).
pub fn palette() -> Palette {
    CURRENT.get()
}

pub fn mode() -> Mode {
    MODE.get()
}

/// `true` when the effective theme is dark.
pub fn is_dark() -> bool {
    match MODE.get() {
        Mode::Dark => true,
        Mode::Light => false,
        Mode::System => system_prefers_dark(),
    }
}

/// Sets the mode and recomputes colours (also call on `WM_SETTINGCHANGE`).
pub fn set_mode(mode: Mode) {
    MODE.set(mode);
    refresh();
}

/// Re-reads system theme and accent.
pub fn refresh() {
    CURRENT.set(build(is_dark(), system_accent().unwrap_or(LUNA_ACCENT)));
}

fn read_dword(subkey: windows::core::PCWSTR, value: windows::core::PCWSTR) -> Option<u32> {
    let mut data = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: Reads a DWORD into a local buffer of the declared size (read-only access).
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            value,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut data).cast::<c_void>()),
            Some(&raw mut size),
        )
    };
    status.is_ok().then_some(data)
}

/// Windows "Choose your app mode": dark unless `AppsUseLightTheme` is 1.
pub fn system_prefers_dark() -> bool {
    read_dword(
        w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        w!("AppsUseLightTheme"),
    ) != Some(1)
}

/// The user's Windows accent colour (`DWM\AccentColor`, stored as ABGR).
pub fn system_accent() -> Option<Color> {
    let abgr = read_dword(w!(r"Software\Microsoft\Windows\DWM"), w!("AccentColor"))?;
    Some(accent_from_abgr(abgr))
}

fn accent_from_abgr(abgr: u32) -> Color {
    let r = (abgr & 0xFF) as u8;
    let g = ((abgr >> 8) & 0xFF) as u8;
    let b = ((abgr >> 16) & 0xFF) as u8;
    rgba(r, g, b, 1.0)
}

#[cfg(test)]
mod tests {
    use super::{accent_from_abgr, build, is_dark, mode, palette, set_mode, Mode, LUNA_ACCENT};

    #[test]
    fn light_and_dark_have_readable_contrast() {
        for dark in [true, false] {
            let p = build(dark, LUNA_ACCENT);
            let lum = |c: luna_render::Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
            let (text, base) = (lum(p.text), lum(p.base));
            assert!(
                (text - base).abs() > 0.6,
                "text/base contrast too low (dark={dark})"
            );
            assert!(p.selected.a < 0.5);
        }
    }

    #[test]
    fn mode_cycles_and_overrides_system() {
        assert_eq!(Mode::System.next().next().next(), Mode::System);
        set_mode(Mode::Light);
        assert!(!is_dark());
        assert!(palette().text.r < 0.5);
        set_mode(Mode::Dark);
        assert!(is_dark() && palette().text.r > 0.5);
        assert_eq!(mode(), Mode::Dark);
    }

    #[test]
    fn decodes_abgr_accent() {
        let c = accent_from_abgr(0xFF_D4_78_00);
        assert_eq!(
            (
                (c.r * 255.0) as u8,
                (c.g * 255.0) as u8,
                (c.b * 255.0) as u8
            ),
            (0x00, 0x78, 0xD4)
        );
    }
}
