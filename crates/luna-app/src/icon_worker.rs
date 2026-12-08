//! Background COM STA worker that initializes WIC + system image lists off the UI thread,
//! pre-warms common file/folder icons in parallel with startup, and extracts requested icons into
//! premultiplied BGRA32 pixels.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use luna_core::thumbs::Image;
use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES,
    SHIL_EXTRALARGE, SHIL_LARGE,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, PostMessageW, HICON};

const PREWARM_TYPES: [&str; 16] = [
    "<dir>", "<file>", "txt", "png", "jpg", "pdf", "zip", "exe", "docx", "xlsx", "mp4", "mp3",
    "rs", "js", "json", "md",
];

pub(super) enum IconReq {
    SmallType {
        cache_key: String,
        probe: String,
        is_dir: bool,
    },
    LargeType {
        cache_key: String,
        probe: String,
        is_dir: bool,
    },
    RealPath {
        cache_key: String,
        path: String,
    },
}

impl IconReq {
    fn cache_key(&self) -> &str {
        match self {
            Self::SmallType { cache_key, .. }
            | Self::LargeType { cache_key, .. }
            | Self::RealPath { cache_key, .. } => cache_key,
        }
    }
}

pub(super) struct IconReply {
    pub cache_key: String,
    pub image: Option<Image>,
}

/// Worker handle created early in `main()` before the HWND exists.
pub struct PendingIcons {
    pub(super) req_tx: Sender<Vec<IconReq>>,
    pub(super) reply_rx: Receiver<IconReply>,
    pub(super) wake: Arc<AtomicBool>,
    pub(super) hwnd: Arc<AtomicUsize>,
}

/// Shell image lists + WIC factory bound to a single COM STA thread.
pub(super) struct ShellIcons {
    wic: IWICImagingFactory,
    list: IImageList,
    list_xl: IImageList,
}

impl ShellIcons {
    /// Requires COM STA to be initialized on the calling thread.
    pub fn new() -> Result<Self> {
        // Prime Windows' per-process system image list before requesting `SHGetImageList`.
        let probe = luna_core::path::to_wide_z("folder");
        let mut info = SHFILEINFOW::default();
        // SAFETY: `probe` is NUL-terminated; ensures shell image list is initialized.
        let _ = unsafe {
            SHGetFileInfoW(
                PCWSTR(probe.as_ptr()),
                FILE_ATTRIBUTE_DIRECTORY,
                Some(&raw mut info),
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
            )
        };
        // SAFETY: Standard in-proc WIC factory creation on a COM-initialized thread.
        let wic: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }?;
        // SAFETY: Returns the shell's shared 32x32 (at 96 DPI) system image list.
        let list: IImageList = unsafe { SHGetImageList(SHIL_LARGE as i32) }?;
        // SAFETY: Same shared system image list at the extra-large size.
        let list_xl: IImageList = unsafe { SHGetImageList(SHIL_EXTRALARGE as i32) }?;
        Ok(Self { wic, list, list_xl })
    }

    pub fn extract(&self, req: &IconReq) -> Option<Image> {
        let hicon = match req {
            IconReq::SmallType { probe, is_dir, .. } => {
                self.shell_icon_for(&self.list, probe, type_attrs(*is_dir), true)
            }
            IconReq::LargeType { probe, is_dir, .. } => {
                self.shell_icon_for(&self.list_xl, probe, type_attrs(*is_dir), true)
            }
            IconReq::RealPath { path, .. } => {
                self.shell_icon_for(&self.list, path, FILE_ATTRIBUTE_NORMAL, false)
            }
        }
        .ok()?;
        let img = self.hicon_to_pixels(hicon);
        // SAFETY: Destroying the icon we received from the image list, exactly once.
        let _ = unsafe { DestroyIcon(hicon) };
        img
    }

    #[cfg(test)]
    pub fn shell_icon(&self, probe: &str, is_dir: bool) -> Result<HICON> {
        self.shell_icon_for(&self.list, probe, type_attrs(is_dir), true)
    }

    #[cfg(test)]
    pub fn has_wic_bitmap(&self, hicon: HICON) -> bool {
        // SAFETY: Valid HICON from `shell_icon` converted via our WIC factory.
        unsafe { self.wic.CreateBitmapFromHICON(hicon) }.is_ok()
    }

    fn icon_index(
        &self,
        name: &str,
        attrs: FILE_FLAGS_AND_ATTRIBUTES,
        by_type: bool,
    ) -> Result<i32> {
        let wide = luna_core::path::to_wide_z(name);
        let mut info = SHFILEINFOW::default();
        let flags = if by_type {
            SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES
        } else {
            SHGFI_SYSICONINDEX
        };
        // SAFETY: `wide` is NUL-terminated and `info` is a correctly sized out struct.
        let ok = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                attrs,
                Some(&raw mut info),
                size_of::<SHFILEINFOW>() as u32,
                flags,
            )
        };
        if ok == 0 {
            return Err(windows::core::Error::from(E_FAIL));
        }
        Ok(info.iIcon)
    }

    fn shell_icon_for(
        &self,
        list: &IImageList,
        name: &str,
        attrs: FILE_FLAGS_AND_ATTRIBUTES,
        by_type: bool,
    ) -> Result<HICON> {
        let idx = self.icon_index(name, attrs, by_type)?;
        // SAFETY: Index came from the shared system image list.
        unsafe { list.GetIcon(idx, ILD_TRANSPARENT.0) }
    }

    fn hicon_to_pixels(&self, hicon: HICON) -> Option<Image> {
        // SAFETY: WIC objects belong to this STA thread; `hicon` is live for the call.
        unsafe {
            let source = self.wic.CreateBitmapFromHICON(hicon).ok()?;
            let converter = self.wic.CreateFormatConverter().ok()?;
            converter
                .Initialize(
                    &source,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeMedianCut,
                )
                .ok()?;
            let (mut width, mut height) = (0u32, 0u32);
            converter.GetSize(&raw mut width, &raw mut height).ok()?;
            if width == 0 || height == 0 {
                return None;
            }
            let stride = width.checked_mul(4)?;
            let mut pixels = vec![0u8; stride.checked_mul(height)? as usize];
            converter
                .CopyPixels(std::ptr::null(), stride, &mut pixels)
                .ok()?;
            Some(Image {
                width,
                height,
                pixels,
            })
        }
    }
}

fn type_attrs(is_dir: bool) -> FILE_FLAGS_AND_ATTRIBUTES {
    if is_dir {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    }
}

fn prewarm_reqs(probe_for: fn(&str) -> String) -> Vec<IconReq> {
    let mut out = Vec::with_capacity(PREWARM_TYPES.len() * 2);
    for key in PREWARM_TYPES {
        out.push(IconReq::SmallType {
            cache_key: key.to_owned(),
            probe: probe_for(key),
            is_dir: key == "<dir>",
        });
    }
    for key in PREWARM_TYPES {
        out.push(IconReq::LargeType {
            cache_key: format!("xl:{key}"),
            probe: probe_for(key),
            is_dir: key == "<dir>",
        });
    }
    out
}

fn wake_hwnd(hwnd: &AtomicUsize, wake: &AtomicBool, notify_msg: u32) {
    let raw = hwnd.load(Ordering::SeqCst);
    if raw != 0 && !wake.swap(true, Ordering::AcqRel) {
        // SAFETY: Posting wake notification to our UI window; drops cleanly if closed.
        let _ = unsafe {
            PostMessageW(
                Some(HWND(raw as *mut std::ffi::c_void)),
                notify_msg,
                WPARAM(0),
                LPARAM(0),
            )
        };
    }
}

fn run_worker(
    req_rx: Receiver<Vec<IconReq>>,
    reply_tx: Sender<IconReply>,
    hwnd: Arc<AtomicUsize>,
    wake: Arc<AtomicBool>,
    notify_msg: u32,
    probe_for: fn(&str) -> String,
    warm_paths: fn() -> Vec<(String, String)>,
) {
    // SAFETY: Dedicated worker thread owns its COM STA apartment for SHGetImageList/WIC.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut shell = ShellIcons::new().ok();
    let mut warmed = HashSet::new();

    let send_one = |req: IconReq,
                    shell: &mut Option<ShellIcons>,
                    warmed: &mut HashSet<String>,
                    skip_warmed: bool|
     -> bool {
        let key = req.cache_key().to_owned();
        if skip_warmed && !warmed.insert(key.clone()) {
            return true;
        }
        if !skip_warmed {
            warmed.insert(key.clone());
        }
        if shell.is_none() {
            *shell = ShellIcons::new().ok();
        }
        let image = shell.as_ref().and_then(|s| s.extract(&req));
        reply_tx
            .send(IconReply {
                cache_key: key,
                image,
            })
            .is_ok()
    };

    let drain_urgent = |shell: &mut Option<ShellIcons>, warmed: &mut HashSet<String>| -> bool {
        let mut sent = false;
        while let Ok(batch) = req_rx.try_recv() {
            for req in batch {
                if !send_one(req, shell, warmed, false) {
                    return false;
                }
                sent = true;
            }
        }
        if sent {
            wake_hwnd(&hwnd, &wake, notify_msg);
        }
        true
    };

    // Pre-warm pure registry/imagelist type icons (<dir>, <file>, ...) FIRST so folder icons are
    // ready in ~2 ms without waiting on real disk/network drive paths.
    let warm_reqs = prewarm_reqs(probe_for).into_iter().chain(
        warm_paths()
            .into_iter()
            .map(|(cache_key, path)| IconReq::RealPath { cache_key, path }),
    );
    for warm in warm_reqs {
        if !drain_urgent(&mut shell, &mut warmed) {
            return;
        }
        if !send_one(warm, &mut shell, &mut warmed, true) {
            return;
        }
    }
    wake_hwnd(&hwnd, &wake, notify_msg);

    while let Ok(mut batch) = req_rx.recv() {
        while let Ok(more) = req_rx.try_recv() {
            batch.extend(more);
        }
        let mut sent_any = false;
        for req in batch {
            if !send_one(req, &mut shell, &mut warmed, false) {
                return;
            }
            sent_any = true;
        }
        if sent_any {
            wake_hwnd(&hwnd, &wake, notify_msg);
        }
    }
}

pub(super) fn spawn(
    notify_msg: u32,
    probe_for: fn(&str) -> String,
    warm_paths: fn() -> Vec<(String, String)>,
) -> PendingIcons {
    let (req_tx, req_rx) = channel::<Vec<IconReq>>();
    let (reply_tx, reply_rx) = channel::<IconReply>();
    let wake = Arc::new(AtomicBool::new(false));
    let hwnd = Arc::new(AtomicUsize::new(0));
    let wake_bg = Arc::clone(&wake);
    let hwnd_bg = Arc::clone(&hwnd);
    std::thread::Builder::new()
        .name("luna-icons".into())
        .spawn(move || {
            run_worker(
                req_rx, reply_tx, hwnd_bg, wake_bg, notify_msg, probe_for, warm_paths,
            )
        })
        .ok();
    PendingIcons {
        req_tx,
        reply_rx,
        wake,
        hwnd,
    }
}
