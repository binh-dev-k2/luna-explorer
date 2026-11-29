//! Rendering primitives for Luna: a GPU device bundle (D3D11 + D2D + DirectComposition +
//! DirectWrite) and safe helpers for drawing into DirectComposition surfaces.

mod color;
mod device;
mod surface;

pub use color::{rgba, Color};
pub use device::GpuDevice;
pub use surface::{draw_surface, px_rect, DrawArea, RectF};
