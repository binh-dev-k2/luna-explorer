use windows::core::Result;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_ALIASED};
use windows::Win32::Graphics::DirectComposition::IDCompositionSurface;
use windows_numerics::Matrix3x2;

/// Pixel rectangle being updated, expressed in the surface's own coordinate space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl DrawArea {
    pub fn to_rect(self) -> RECT {
        RECT {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
        }
    }

    pub fn is_empty(self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }
}

/// Direct2D float rectangle.
pub type RectF = D2D_RECT_F;

/// Converts float pixel coordinates to a Direct2D rectangle.
pub fn px_rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

/// Saved Direct2D transform matrix returned by [`push_offset_x`].
#[derive(Clone, Copy)]
pub struct SavedTransform(Matrix3x2);

/// Saves current transform and translates by `(dx, dy)` pixels.
pub fn push_xy(dc: &ID2D1DeviceContext, dx: f32, dy: f32) -> SavedTransform {
    let mut orig = Matrix3x2::default();
    // SAFETY: `dc` is a valid `ID2D1DeviceContext` reference and `&raw mut orig` points to aligned writable stack storage.
    unsafe {
        dc.GetTransform(&raw mut orig);
        let shifted = Matrix3x2 {
            M31: orig.M31 + dx,
            M32: orig.M32 + dy,
            ..orig
        };
        dc.SetTransform(&shifted);
    }
    SavedTransform(orig)
}

/// Saves the current Direct2D transform and translates the horizontal origin by `dx` pixels.
pub fn push_offset_x(dc: &ID2D1DeviceContext, dx: f32) -> SavedTransform {
    push_xy(dc, dx, 0.0)
}

/// Restores a Direct2D transform previously saved by [`push_offset_x`].
pub fn restore_transform(dc: &ID2D1DeviceContext, saved: SavedTransform) {
    // SAFETY: `dc` is a valid `ID2D1DeviceContext` reference and `saved.0` is a valid transform returned by `GetTransform`.
    unsafe { dc.SetTransform(&saved.0) };
}

/// Saves current transform and applies isotropic scale around `(cx, cy)` plus optional offset `(dx, dy)`.
pub fn push_scale_center(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    scale: f32,
    dx: f32,
    dy: f32,
) -> SavedTransform {
    let mut orig = Matrix3x2::default();
    // SAFETY: `dc` is live and `orig` points to writable stack storage.
    unsafe {
        dc.GetTransform(&raw mut orig);
        let scaled = Matrix3x2 {
            M11: scale,
            M12: 0.0,
            M21: 0.0,
            M22: scale,
            M31: orig.M31 + cx * (1.0 - scale) + dx,
            M32: orig.M32 + cy * (1.0 - scale) + dy,
        };
        dc.SetTransform(&scaled);
    }
    SavedTransform(orig)
}

/// Updates `area` of a DirectComposition surface with Direct2D.
///
/// The closure draws in surface coordinates (the atlas offset DirectComposition returns is
/// applied as a transform). The area is cleared to `clear` first because DirectComposition
/// leaves the update region's previous contents undefined.
pub fn draw_surface<F>(
    surface: &IDCompositionSurface,
    area: DrawArea,
    clear: D2D1_COLOR_F,
    draw: F,
) -> Result<()>
where
    F: FnOnce(&ID2D1DeviceContext) -> Result<()>,
{
    if area.is_empty() {
        return Ok(());
    }
    let rect = area.to_rect();
    let mut offset = POINT::default();
    // SAFETY: `rect` and `offset` outlive the call; the surface was created by a DComp device
    // that owns a D2D device, so requesting `ID2D1DeviceContext` is valid.
    let dc: ID2D1DeviceContext =
        unsafe { surface.BeginDraw(Some(&raw const rect), &raw mut offset) }?;
    let dx = (offset.x - area.left) as f32;
    let dy = (offset.y - area.top) as f32;
    let clip = px_rect(
        area.left as f32,
        area.top as f32,
        area.right as f32,
        area.bottom as f32,
    );
    // SAFETY: `dc` is valid between BeginDraw and EndDraw; all pointers reference locals.
    let drawn = unsafe {
        dc.SetTransform(&Matrix3x2::translation(dx, dy));
        dc.PushAxisAlignedClip(&raw const clip, D2D1_ANTIALIAS_MODE_ALIASED);
        dc.Clear(Some(&raw const clear));
        let result = draw(&dc);
        dc.PopAxisAlignedClip();
        result
    };
    // SAFETY: Matches the successful BeginDraw above; must run even if drawing failed.
    let ended = unsafe { surface.EndDraw() };
    drawn.and(ended)
}

#[cfg(test)]
mod tests {
    use super::DrawArea;

    #[test]
    fn empty_area_detection() {
        let a = DrawArea {
            left: 0,
            top: 10,
            right: 100,
            bottom: 10,
        };
        assert!(a.is_empty());
        let b = DrawArea {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        };
        assert!(!b.is_empty());
        assert_eq!(b.to_rect().right, 1);
    }
}
