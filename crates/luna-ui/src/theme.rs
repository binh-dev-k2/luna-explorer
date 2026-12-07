//! Luna's own spike palette and text formats (not derived from any other product).

pub use crate::palette::palette;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
};

/// Logical (96-DPI) metrics.
pub const ROW_DIP: f32 = 28.0;
pub const HEADER_DIP: f32 = 34.0;
pub const FONT_DIP: f32 = 13.0;
pub const SCROLLBAR_DIP: f32 = 6.0;

/// Text formats sized for the current DPI scale (sizes in physical pixels).
pub struct Fonts {
    pub body: IDWriteTextFormat,
    pub body_right: IDWriteTextFormat,
    pub header: IDWriteTextFormat,
    /// Semi-bold, centred (buttons and chips).
    pub header_center: IDWriteTextFormat,
    pub mono: IDWriteTextFormat,
    pub mono_sm: IDWriteTextFormat,
    pub mono_lg: IDWriteTextFormat,
    /// Segoe MDL2 Assets glyph font (present on Windows 10 and 11).
    pub icons: IDWriteTextFormat,
    /// Larger text for the path bar.
    pub title: IDWriteTextFormat,
    /// Page titles.
    pub display: IDWriteTextFormat,
    /// Centered, wrapping labels under grid tiles.
    pub caption: IDWriteTextFormat,
    /// Leading-aligned subtitle / hint labels (settings descriptions, footers).
    pub caption_left: IDWriteTextFormat,
}

impl Fonts {
    pub fn new(dwrite: &IDWriteFactory, scale: f32) -> Result<Self> {
        let size = FONT_DIP * scale;
        Ok(Self {
            body: make(
                dwrite,
                size,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?,
            body_right: make(
                dwrite,
                size,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?,
            header: make(
                dwrite,
                size * 0.92,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?,
            header_center: make(
                dwrite,
                size * 0.92,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?,
            mono: make_family(
                dwrite,
                w!("Cascadia Mono"),
                size * 0.95,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?,
            mono_sm: make_family(
                dwrite,
                w!("Cascadia Mono"),
                size * 0.82,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?,
            mono_lg: make_family(
                dwrite,
                w!("Cascadia Mono"),
                size * 1.12,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?,
            icons: make_family(
                dwrite,
                w!("Segoe MDL2 Assets"),
                size * 1.05,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?,
            title: make(
                dwrite,
                size * 1.08,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?,
            display: make(
                dwrite,
                size * 2.1,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?,
            caption: make_caption(dwrite, size * 0.95)?,
            caption_left: make(
                dwrite,
                size * 0.88,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?,
        })
    }
}

fn make(
    dwrite: &IDWriteFactory,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
) -> Result<IDWriteTextFormat> {
    // SAFETY: Static wide-string literals; a null collection selects the system collection.
    let format = unsafe {
        dwrite.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-us"),
        )
    }?;
    configure(&format, align)?;
    add_ellipsis(dwrite, &format)?;
    Ok(format)
}

/// Text that does not fit ends with "…" instead of being cut mid-character.
fn add_ellipsis(dwrite: &IDWriteFactory, format: &IDWriteTextFormat) -> Result<()> {
    // SAFETY: Configuring our own freshly created format with a sign made from it.
    unsafe {
        let sign = dwrite.CreateEllipsisTrimmingSign(format)?;
        let trimming = windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING {
            granularity:
                windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        format.SetTrimming(&raw const trimming, &sign)
    }
}

fn make_family(
    dwrite: &IDWriteFactory,
    family: PCWSTR,
    size: f32,
    align: DWRITE_TEXT_ALIGNMENT,
) -> Result<IDWriteTextFormat> {
    // SAFETY: `family` is a static wide string; DirectWrite falls back if the font is missing.
    let format = unsafe {
        dwrite.CreateTextFormat(
            family,
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-us"),
        )
    }?;
    configure(&format, align)?;
    Ok(format)
}

fn make_caption(dwrite: &IDWriteFactory, size: f32) -> Result<IDWriteTextFormat> {
    let format = make(
        dwrite,
        size,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_CENTER,
    )?;
    // SAFETY: Adjusting our own freshly created format.
    unsafe {
        format.SetParagraphAlignment(
            windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
        )?;
        format.SetWordWrapping(windows::Win32::Graphics::DirectWrite::DWRITE_WORD_WRAPPING_WRAP)?;
        // Long names end with "…" on the last line that fits instead of a clipped half line.
        let sign = dwrite.CreateEllipsisTrimmingSign(&format)?;
        let trimming = windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING {
            granularity:
                windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        format.SetTrimming(&raw const trimming, &sign)?;
    }
    Ok(format)
}

fn configure(format: &IDWriteTextFormat, align: DWRITE_TEXT_ALIGNMENT) -> Result<()> {
    // SAFETY: Setters on a freshly created, exclusively owned text format.
    unsafe {
        format.SetTextAlignment(align)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)
    }
}
