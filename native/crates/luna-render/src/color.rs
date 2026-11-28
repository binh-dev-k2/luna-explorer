use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

/// Straight (non-premultiplied) RGBA color in the 0.0..=1.0 range, as Direct2D expects.
pub type Color = D2D1_COLOR_F;

/// Builds a color from 8-bit channels and a 0.0..=1.0 alpha.
pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

#[cfg(test)]
mod tests {
    use super::rgba;

    #[test]
    fn converts_8bit_channels_to_unit_range() {
        let c = rgba(255, 0, 51, 0.5);
        assert!((c.r - 1.0).abs() < f32::EPSILON);
        assert!(c.g.abs() < f32::EPSILON);
        assert!((c.b - 0.2).abs() < 1e-6);
        assert!((c.a - 0.5).abs() < f32::EPSILON);
    }
}
