use windows::core::{Error, Interface, Result};
use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Device, ID2D1Factory1, D2D1_FACTORY_OPTIONS,
    D2D1_FACTORY_TYPE_SINGLE_THREADED,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL,
    D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;

const FEATURE_LEVELS: [D3D_FEATURE_LEVEL; 4] = [
    D3D_FEATURE_LEVEL_11_1,
    D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_10_0,
];

/// Every GPU object a Luna window needs. Recreate the whole bundle when the device is lost.
pub struct GpuDevice {
    d3d: ID3D11Device,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub dcomp: IDCompositionDesktopDevice,
    pub dwrite: IDWriteFactory,
    /// `true` when running on the WARP software rasterizer (no usable GPU).
    pub is_software: bool,
}

impl GpuDevice {
    /// Creates a hardware device, falling back to WARP when no GPU is available.
    pub fn new() -> Result<Self> {
        let (d3d, is_software) = match create_d3d(D3D_DRIVER_TYPE_HARDWARE) {
            Ok(dev) => (dev, false),
            Err(_) => (create_d3d(D3D_DRIVER_TYPE_WARP)?, true),
        };
        let dxgi: IDXGIDevice = d3d.cast()?;
        let options = D2D1_FACTORY_OPTIONS::default();
        // SAFETY: `options` lives for the duration of the call; the factory type is valid.
        let d2d_factory: ID2D1Factory1 = unsafe {
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&raw const options))
        }?;
        // SAFETY: `dxgi` is a live DXGI device created above with BGRA support.
        let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi) }?;
        // SAFETY: Passing the D2D device lets DirectComposition surfaces hand out D2D contexts.
        let dcomp: IDCompositionDesktopDevice = unsafe { DCompositionCreateDevice2(&d2d_device) }?;
        // SAFETY: Creating the process-wide shared DirectWrite factory has no preconditions.
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }?;
        Ok(Self {
            d3d,
            d2d_factory,
            d2d_device,
            dcomp,
            dwrite,
            is_software,
        })
    }

    /// Returns `true` when the D3D device was removed or reset and the bundle must be recreated.
    pub fn is_lost(&self) -> bool {
        // SAFETY: `GetDeviceRemovedReason` only reads device state.
        unsafe { self.d3d.GetDeviceRemovedReason() }.is_err()
    }
}

fn create_d3d(driver: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device: Option<ID3D11Device> = None;
    // SAFETY: Out-pointer targets a local `Option` that outlives the call; feature levels are static.
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&FEATURE_LEVELS),
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            None,
        )
    }?;
    device.ok_or_else(|| Error::from(E_FAIL))
}
