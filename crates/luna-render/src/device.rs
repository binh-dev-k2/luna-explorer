use windows::core::{Error, Interface, Result};
use windows::Win32::Foundation::{E_FAIL, HMODULE, HWND, LUID, POINT, RECT};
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
    D3D11CreateDevice, ID3D11Device, ID3D11Multithread, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIFactory2,
    IDXGIFactory6, IDXGISwapChain1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_MINIMUM_POWER,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    MonitorFromPoint, MonitorFromRect, MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONEAREST,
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
    pub adapter_luid: (i32, u32),
    pub monitor_raw: isize,
}

// SAFETY: `ID3D11Device` creation is thread-safe and ownership is moved once to the UI thread
// before creating single-threaded D2D/DirectComposition resources.
unsafe impl Send for PendingD3d {}

/// Returns the monitor handle currently containing the largest portion of `hwnd`.
pub fn monitor_for_window(hwnd: HWND) -> HMONITOR {
    // SAFETY: Standard Win32 query on a window handle.
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }
}

/// Returns the monitor handle best intersecting the given screen rectangle.
pub fn monitor_from_rect(left: i32, top: i32, right: i32, bottom: i32) -> HMONITOR {
    let rc = RECT {
        left,
        top,
        right,
        bottom,
    };
    // SAFETY: `rc` is a live local stack struct.
    unsafe { MonitorFromRect(&raw const rc, MONITOR_DEFAULTTONEAREST) }
}

/// Returns the monitor handle closest to screen point `(x, y)`.
pub fn monitor_from_point(x: i32, y: i32) -> HMONITOR {
    // SAFETY: `MonitorFromPoint` takes a value struct with no preconditions.
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) }
}

/// Spawns a background thread to create the D3D11 device using an upfront monitor guess.
pub fn spawn_d3d_with_guess(
    guess: impl FnOnce() -> isize + Send + 'static,
) -> std::thread::JoinHandle<Result<PendingD3d>> {
    std::thread::spawn(move || {
        let mon_raw = guess();
        let monitor = HMONITOR(mon_raw as *mut core::ffi::c_void);
        let (d3d, is_software, adapter_name, adapter_luid) = create_d3d_for_monitor(monitor)?;
        Ok(PendingD3d {
            d3d,
            is_software,
            adapter_name,
            adapter_luid,
            monitor_raw: mon_raw,
        })
    })
}

/// Spawns a background thread to create a D3D11 device matching the primary monitor.
pub fn spawn_d3d() -> std::thread::JoinHandle<Result<PendingD3d>> {
    spawn_d3d_with_guess(|| monitor_from_point(0, 0).0 as isize)
}

/// Every GPU object a Luna window needs. Recreate the whole bundle when the device is lost
/// or the window moves to a monitor driven by a different GPU adapter.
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
    /// DXGI adapter LUID (`(HighPart, LowPart)`) backing this device.
    pub adapter_luid: (i32, u32),
}

impl GpuDevice {
    /// Creates a hardware device matching the primary monitor, falling back to minimum-power / WARP.
    pub fn new() -> Result<Self> {
        Self::new_for_monitor(monitor_from_point(0, 0))
    }

    /// Creates a hardware device on the DXGI adapter driving `monitor`.
    pub fn new_for_monitor(monitor: HMONITOR) -> Result<Self> {
        let (d3d, is_software, adapter_name, adapter_luid) = create_d3d_for_monitor(monitor)?;
        Self::from_d3d(d3d, is_software, adapter_name, adapter_luid)
    }

    /// Creates a CPU WARP software device (used for fallback under device-lost storms or GPU overload).
    pub fn new_warp() -> Result<Self> {
        let d3d = create_d3d(None, D3D_DRIVER_TYPE_WARP)?;
        let luid = device_adapter_info(&d3d).map_or((0, 0), |(_, l)| l);
        Self::from_d3d(
            d3d,
            true,
            "Microsoft Basic Render Driver (WARP)".to_owned(),
            luid,
        )
    }

    /// Finishes UI-thread D2D/DComp/DirectWrite setup from a worker-created [`PendingD3d`].
    pub fn from_pending(pending: PendingD3d) -> Result<Self> {
        Self::from_d3d(
            pending.d3d,
            pending.is_software,
            pending.adapter_name,
            pending.adapter_luid,
        )
    }

    /// Creates D2D/DComp/DirectWrite on the UI thread around an existing [`ID3D11Device`].
    pub fn from_d3d(
        d3d: ID3D11Device,
        is_software: bool,
        adapter_name: String,
        adapter_luid: (i32, u32),
    ) -> Result<Self> {
        let dxgi: IDXGIDevice = d3d.cast()?;
        if let Ok(mt) = d3d.cast::<ID3D11Multithread>() {
            // SAFETY: Enables thread-safe access when sharing `d3d` with Media Foundation.
            let _ = unsafe { mt.SetMultithreadProtected(true) };
        }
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
            adapter_luid,
        })
    }

    /// Exposes the underlying `ID3D11Device` for shared Media Foundation DXGI playback.
    pub fn d3d_device(&self) -> &ID3D11Device {
        &self.d3d
    }

    /// Creates a DirectComposition flip-model swapchain (`BGRA8`) on this adapter for video frames.
    pub fn create_composition_swapchain(&self, w: u32, h: u32) -> Result<IDXGISwapChain1> {
        let dxgi: IDXGIDevice = self.d3d.cast()?;
        // SAFETY: Traverses live DXGI hierarchy to create a composition swapchain on our device.
        unsafe {
            let adapter = dxgi.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w.max(2),
                Height: h.max(2),
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: 0,
            };
            factory.CreateSwapChainForComposition(&self.d3d, &raw const desc, None)
        }
    }

    /// Returns `true` when the D3D device was removed or reset and the bundle must be recreated.
    pub fn is_lost(&self) -> bool {
        // SAFETY: `GetDeviceRemovedReason` only reads device state.
        unsafe { self.d3d.GetDeviceRemovedReason() }.is_err()
    }
}

fn luid_pair(luid: LUID) -> (i32, u32) {
    (luid.HighPart, luid.LowPart)
}

/// Returns the DXGI adapter LUID (`(HighPart, LowPart)`) owning the output matching `monitor`.
pub fn adapter_luid_for_monitor(monitor: HMONITOR) -> Option<(i32, u32)> {
    pick_adapter_for_monitor(monitor).map(|(_, _, luid)| luid)
}

/// Creates the `ID3D11Device` on the adapter whose output matches `monitor`, falling back to
/// minimum-power, default hardware, then WARP.
pub fn create_d3d_for_monitor(
    monitor: HMONITOR,
) -> Result<(ID3D11Device, bool, String, (i32, u32))> {
    if !monitor.is_invalid() {
        if let Some((adapter, name, luid)) = pick_adapter_for_monitor(monitor) {
            if let Ok(base) = adapter.cast::<IDXGIAdapter>() {
                if let Ok(dev) = create_d3d(Some(&base), D3D_DRIVER_TYPE_UNKNOWN) {
                    return Ok((dev, false, name, luid));
                }
            }
        }
    }
    if let Some((adapter, name, luid)) = pick_min_power_adapter() {
        if let Ok(base) = adapter.cast::<IDXGIAdapter>() {
            if let Ok(dev) = create_d3d(Some(&base), D3D_DRIVER_TYPE_UNKNOWN) {
                return Ok((dev, false, name, luid));
            }
        }
    }
    match create_d3d(None, D3D_DRIVER_TYPE_HARDWARE) {
        Ok(dev) => {
            let (name, luid) = device_adapter_info(&dev)
                .unwrap_or_else(|| ("Hardware Default".to_owned(), (0, 0)));
            Ok((dev, false, name, luid))
        }
        Err(_) => {
            let dev = create_d3d(None, D3D_DRIVER_TYPE_WARP)?;
            let luid = device_adapter_info(&dev).map_or((0, 0), |(_, l)| l);
            Ok((dev, true, "WARP".to_owned(), luid))
        }
    }
}

fn pick_adapter_for_monitor(monitor: HMONITOR) -> Option<(IDXGIAdapter1, String, (i32, u32))> {
    if monitor.is_invalid() {
        return None;
    }
    // SAFETY: Standard DXGI factory creation and adapter/output enumeration on the local system.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    for a_idx in 0..16 {
        // SAFETY: Enumerating adapters in order from `factory`.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(a_idx) }) else {
            break;
        };
        // SAFETY: Reading fixed-size descriptor struct for `adapter`.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        for o_idx in 0..16 {
            // SAFETY: Enumerating outputs attached to `adapter`.
            let Ok(output) = (unsafe { adapter.EnumOutputs(o_idx) }) else {
                break;
            };
            // SAFETY: Reading `DXGI_OUTPUT_DESC` for `output`.
            if let Ok(od) = unsafe { output.GetDesc() } {
                if od.Monitor == monitor {
                    return Some((
                        adapter,
                        adapter_name_from_desc(&desc.Description),
                        luid_pair(desc.AdapterLuid),
                    ));
                }
            }
        }
    }
    None
}

fn adapter_name_from_desc(raw: &[u16; 128]) -> String {
    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..end]).trim().to_owned()
}

fn pick_min_power_adapter() -> Option<(IDXGIAdapter1, String, (i32, u32))> {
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
        return Some((
            adapter,
            adapter_name_from_desc(&desc.Description),
            luid_pair(desc.AdapterLuid),
        ));
    }
    None
}

fn device_adapter_info(dev: &ID3D11Device) -> Option<(String, (i32, u32))> {
    let dxgi: IDXGIDevice = dev.cast().ok()?;
    // SAFETY: `dxgi` is a live DXGI device returning its backing adapter.
    let adapter: IDXGIAdapter = unsafe { dxgi.GetAdapter() }.ok()?;
    let a1: IDXGIAdapter1 = adapter.cast().ok()?;
    // SAFETY: Reading fixed-size descriptor struct for `a1`.
    let desc = unsafe { a1.GetDesc1() }.ok()?;
    Some((
        adapter_name_from_desc(&desc.Description),
        luid_pair(desc.AdapterLuid),
    ))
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
