use windows::core::{Error, Interface, Result};
use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Device, ID2D1Factory1, D2D1_FACTORY_OPTIONS,
    D2D1_FACTORY_TYPE_SINGLE_THREADED,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP,
    D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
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
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIFactory6,
    DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_MINIMUM_POWER,
};

const FEATURE_LEVELS: [D3D_FEATURE_LEVEL; 4] = [
    D3D_FEATURE_LEVEL_11_1,
    D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_10_0,
];

/// Result of creating the `ID3D11Device` on a worker thread so D3D initialization overlaps
/// `CreateWindowExW` and prefs loading.
pub struct PendingD3d {
    d3d: ID3D11Device,
    is_software: bool,
    adapter_name: String,
}

// SAFETY: `ID3D11Device` creation is thread-safe and ownership is moved once to the UI thread
// before creating single-threaded D2D/DirectComposition resources.
unsafe impl Send for PendingD3d {}

/// Spawns a background thread to pick the minimum-power DXGI adapter and create the D3D11 device.
pub fn spawn_d3d() -> std::thread::JoinHandle<Result<PendingD3d>> {
    std::thread::spawn(|| {
        let (d3d, is_software, adapter_name) = create_d3d_device()?;
        Ok(PendingD3d {
            d3d,
            is_software,
            adapter_name,
        })
    })
}

/// Every GPU object a Luna window needs. Recreate the whole bundle when the device is lost.
pub struct GpuDevice {
    d3d: ID3D11Device,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub dcomp: IDCompositionDesktopDevice,
    pub dwrite: IDWriteFactory,
    /// `true` when running on the WARP software rasterizer (no usable GPU).
    pub is_software: bool,
    /// Human-readable DXGI adapter description chosen during device creation.
    pub adapter_name: String,
}

impl GpuDevice {
    /// Creates a minimum-power hardware device, falling back to default hardware then WARP.
    pub fn new() -> Result<Self> {
        let (d3d, is_software, adapter_name) = create_d3d_device()?;
        Self::from_d3d(d3d, is_software, adapter_name)
    }

    /// Finishes UI-thread D2D/DComp/DirectWrite setup from a worker-created [`PendingD3d`].
    pub fn from_pending(pending: PendingD3d) -> Result<Self> {
        Self::from_d3d(pending.d3d, pending.is_software, pending.adapter_name)
    }

    /// Creates D2D/DComp/DirectWrite on the UI thread around an existing [`ID3D11Device`].
    pub fn from_d3d(d3d: ID3D11Device, is_software: bool, adapter_name: String) -> Result<Self> {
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
            adapter_name,
        })
    }

    /// Returns `true` when the D3D device was removed or reset and the bundle must be recreated.
    pub fn is_lost(&self) -> bool {
        // SAFETY: `GetDeviceRemovedReason` only reads device state.
        unsafe { self.d3d.GetDeviceRemovedReason() }.is_err()
    }
}

/// Picks the minimum-power hardware adapter (`DXGI_GPU_PREFERENCE_MINIMUM_POWER`) and creates its
/// `ID3D11Device`, falling back to default hardware then WARP.
///
/// Trade-off: preferring the integrated/low-power GPU avoids waking a discrete GPU on hybrid
/// laptops (saving startup latency and memory), but can be slower on external monitors wired
/// directly to the discrete GPU because DWM must perform cross-adapter surface copies.
pub fn create_d3d_device() -> Result<(ID3D11Device, bool, String)> {
    if let Some((adapter, name)) = pick_min_power_adapter() {
        if let Ok(base) = adapter.cast::<IDXGIAdapter>() {
            if let Ok(dev) = create_d3d(Some(&base), D3D_DRIVER_TYPE_UNKNOWN) {
                return Ok((dev, false, name));
            }
        }
    }
    match create_d3d(None, D3D_DRIVER_TYPE_HARDWARE) {
        Ok(dev) => {
            let name = device_adapter_name(&dev).unwrap_or_else(|| "Hardware Default".to_owned());
            Ok((dev, false, name))
        }
        Err(_) => {
            let dev = create_d3d(None, D3D_DRIVER_TYPE_WARP)?;
            Ok((dev, true, "WARP".to_owned()))
        }
    }
}

fn adapter_name_from_desc(raw: &[u16; 128]) -> String {
    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..end]).trim().to_owned()
}

fn pick_min_power_adapter() -> Option<(IDXGIAdapter1, String)> {
    // SAFETY: Standard DXGI factory creation and adapter enumeration on the local system.
    let factory: IDXGIFactory6 = unsafe { CreateDXGIFactory1() }.ok()?;
    for idx in 0..8 {
        // SAFETY: Enumerating adapters in preference order from `factory`.
        let Ok(adapter) = (unsafe {
            factory
                .EnumAdapterByGpuPreference::<IDXGIAdapter1>(idx, DXGI_GPU_PREFERENCE_MINIMUM_POWER)
        }) else {
            break;
        };
        // SAFETY: Reading fixed-size descriptor struct for `adapter`.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        return Some((adapter, adapter_name_from_desc(&desc.Description)));
    }
    None
}

fn device_adapter_name(dev: &ID3D11Device) -> Option<String> {
    let dxgi: IDXGIDevice = dev.cast().ok()?;
    // SAFETY: `dxgi` is a live DXGI device returning its backing adapter.
    let adapter: IDXGIAdapter = unsafe { dxgi.GetAdapter() }.ok()?;
    let a1: IDXGIAdapter1 = adapter.cast().ok()?;
    // SAFETY: Reading fixed-size descriptor struct for `a1`.
    let desc = unsafe { a1.GetDesc1() }.ok()?;
    Some(adapter_name_from_desc(&desc.Description))
}

fn create_d3d(adapter: Option<&IDXGIAdapter>, driver: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device: Option<ID3D11Device> = None;
    // SAFETY: Out-pointer targets a local `Option` that outlives the call; feature levels are static.
    unsafe {
        D3D11CreateDevice(
            adapter,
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
