//! In-memory JPEG q85 encoding via WIC (`CreateStreamOnHGlobal` + `IPropertyBag2`)
//! for opaque cached thumbnails, plus RAII COM apartment guard for standalone callers.

use std::ffi::c_void;

use windows::core::PWSTR;
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
    IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::StructuredStorage::{
    CreateStreamOnHGlobal, GetHGlobalFromStream, PROPBAG2,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IStream, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Variant::VARIANT;

struct ComGuard(bool);

impl ComGuard {
    fn enter() -> Self {
        // SAFETY: Ensures COM is initialized on the calling worker/test thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Matches successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

pub fn encode_jpeg_q85(width: u32, height: u32, bgra: &[u8]) -> Option<Vec<u8>> {
    if width == 0
        || height == 0
        || bgra.len()
            != (width as usize)
                .checked_mul(height as usize)?
                .checked_mul(4)?
    {
        return None;
    }
    let _com = ComGuard::enter();
    // SAFETY: All COM objects, HGLOBAL lock, and WIC buffers are local and bounded to (width, height).
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let mem_stream: IStream = CreateStreamOnHGlobal(HGLOBAL::default(), true).ok()?;
        let wic_stream = wic.CreateStream().ok()?;
        wic_stream.InitializeFromIStream(&mem_stream).ok()?;

        let encoder = wic
            .CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())
            .ok()?;
        encoder
            .Initialize(&wic_stream, WICBitmapEncoderNoCache)
            .ok()?;

        let mut frame = None;
        let mut bag = None;
        encoder.CreateNewFrame(&raw mut frame, &raw mut bag).ok()?;
        let frame = frame?;
        if let Some(pb) = bag {
            let mut key: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
            let prop = PROPBAG2 {
                pstrName: PWSTR(key.as_mut_ptr()),
                ..Default::default()
            };
            let var = VARIANT::from(0.85_f32);
            let _ = pb.Write(1, &raw const prop, &raw const var);
        }
        frame.Initialize(None).ok()?;
        frame.SetSize(width, height).ok()?;
        let mut pf = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&raw mut pf).ok()?;

        let bgr_stride = width * 3;
        let mut bgr = vec![0u8; (bgr_stride * height) as usize];
        for (src, dst) in bgra.chunks_exact(4).zip(bgr.chunks_exact_mut(3)) {
            dst[0] = src[0];
            dst[1] = src[1];
            dst[2] = src[2];
        }
        frame.WritePixels(height, bgr_stride, &bgr).ok()?;
        frame.Commit().ok()?;
        encoder.Commit().ok()?;

        let hglob = GetHGlobalFromStream(&mem_stream).ok()?;
        let sz = GlobalSize(hglob);
        if sz == 0 {
            return None;
        }
        let ptr: *const c_void = GlobalLock(hglob);
        if ptr.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(ptr.cast::<u8>(), sz);
        let out = slice.to_vec();
        let _ = GlobalUnlock(hglob);
        Some(out)
    }
}

pub(super) fn decode_cached_jpeg(
    bytes: &[u8],
    expected_w: u32,
    expected_h: u32,
) -> Option<Vec<u8>> {
    let _com = ComGuard::enter();
    let (w, h, px) = crate::embedded_thumb::decode_bytes_box(bytes, expected_w, expected_h)?;
    if w == expected_w && h == expected_h {
        Some(px)
    } else {
        None
    }
}
