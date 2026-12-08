//! Rendering primitives for Luna: a GPU device bundle (D3D11 + D2D + DirectComposition +
//! DirectWrite) and safe helpers for drawing into DirectComposition surfaces.

mod color;
mod device;
mod surface;

pub use color::{rgba, Color};
pub use device::{
    adapter_luid_for_monitor, monitor_for_window, monitor_from_point, monitor_from_rect, spawn_d3d,
    spawn_d3d_with_guess, GpuDevice, PendingD3d,
};
pub use surface::{
    draw_surface, push_offset_x, push_scale_center, push_xy, px_rect, restore_transform, DrawArea,
    RectF, SavedTransform,
};
