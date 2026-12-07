//! Rendering primitives for Luna: a GPU device bundle (D3D11 + D2D + DirectComposition +
//! DirectWrite) and safe helpers for drawing into DirectComposition surfaces.

mod color;
mod device;
mod surface;

pub use color::{rgba, Color};
pub use device::{spawn_d3d, GpuDevice, PendingD3d};
pub use surface::{
    draw_surface, push_offset_x, push_scale_center, push_xy, px_rect, restore_transform, DrawArea,
    RectF, SavedTransform,
};
