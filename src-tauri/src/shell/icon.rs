use crate::error::AppError;
use crate::shell::sta::StaRunner;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes raw bytes to standard RFC 4648 base64 without extra dependencies.
pub fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[((n >> 18) & 0x3F) as usize] as char);
        out.push(B64[((n >> 12) & 0x3F) as usize] as char);
        let c2 = if chunk.len() > 1 {
            B64[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        };
        let c3 = if chunk.len() > 2 {
            B64[(n & 0x3F) as usize] as char
        } else {
            '='
        };
        out.push(c2);
        out.push(c3);
    }
    out
}

/// Fixed-capacity LRU cache mapping icon keys to PNG data URLs.
pub struct IconCache {
    capacity: usize,
    seq: u64,
    map: HashMap<String, (String, u64)>,
    order: VecDeque<(String, u64)>,
}

impl IconCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            seq: 0,
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn get(&mut self, key: &str) -> Option<String> {
        let (val, slot_seq) = self.map.get_mut(key)?;
        self.seq = self.seq.wrapping_add(1);
        *slot_seq = self.seq;
        self.order.push_back((key.to_owned(), self.seq));
        Some(val.clone())
    }

    pub fn insert(&mut self, key: String, value: String) {
        if !self.map.contains_key(&key) && self.map.len() >= self.capacity {
            while let Some((oldest_key, oldest_seq)) = self.order.pop_front() {
                if self.map.get(&oldest_key).map(|(_, s)| *s) == Some(oldest_seq) {
                    self.map.remove(&oldest_key);
                    break;
                }
            }
        }
        self.seq = self.seq.wrapping_add(1);
        self.map.insert(key.clone(), (value, self.seq));
        self.order.push_back((key, self.seq));
    }
}

struct IconGuard(HICON);
impl Drop for IconGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned icon handle returned by `SHGetFileInfoW`.
            let _ = unsafe { DestroyIcon(self.0) };
        }
    }
}

struct BitmapGuard(HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned GDI bitmap handle returned by `GetIconInfo`.
            let _ = unsafe { DeleteObject(HGDIOBJ(self.0 .0)) };
        }
    }
}

struct DcGuard(HDC);
impl Drop for DcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was created by `CreateCompatibleDC`.
            let _ = unsafe { DeleteDC(self.0) };
        }
    }
}

fn read_dib_32(hdc: HDC, hbm: HBITMAP, w: i32, h: i32) -> Result<Vec<u8>, AppError> {
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    // SAFETY: `hdc` and `hbm` are valid handles and `buf` matches `w * h * 4` bytes.
    let lines = unsafe {
        GetDIBits(
            hdc,
            hbm,
            0,
            h as u32,
            Some(buf.as_mut_ptr().cast::<c_void>()),
            &raw mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        return Err(AppError::Internal(
            "Không đọc được dữ liệu pixel biểu tượng".into(),
        ));
    }
    Ok(buf)
}

fn apply_mask_alpha(hdc: HDC, mask: HBITMAP, w: i32, h: i32, bgra: &mut [u8]) {
    if let Ok(mask_bits) = read_dib_32(hdc, mask, w, h) {
        for (px, mk) in bgra.chunks_exact_mut(4).zip(mask_bits.chunks_exact(4)) {
            let is_transparent = mk[0] == 255 && mk[1] == 255 && mk[2] == 255;
            px[3] = if is_transparent { 0 } else { 255 };
        }
    }
}

fn bitmap_dimensions(bm: HBITMAP, is_mono: bool) -> Result<(i32, i32), AppError> {
    let mut bmp = BITMAP::default();
    // SAFETY: `bm` is a valid bitmap handle and `bmp` receives `BITMAP` metadata.
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(bm.0),
            size_of::<BITMAP>() as i32,
            Some((&raw mut bmp).cast::<c_void>()),
        )
    };
    if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
        return Err(AppError::Internal(
            "Kích thước biểu tượng không hợp lệ".into(),
        ));
    }
    let h = if is_mono {
        (bmp.bmHeight / 2).max(1)
    } else {
        bmp.bmHeight
    };
    Ok((bmp.bmWidth, h))
}

fn hicon_to_rgba(hicon: HICON) -> Result<(u32, u32, Vec<u8>), AppError> {
    let mut info = ICONINFO::default();
    // SAFETY: `hicon` is valid and `info` is an initialized mutable `ICONINFO`.
    unsafe { GetIconInfo(hicon, &raw mut info) }.map_err(|e| AppError::Internal(e.to_string()))?;
    let color_guard = BitmapGuard(info.hbmColor);
    let mask_guard = BitmapGuard(info.hbmMask);
    let is_mono = color_guard.0.is_invalid();
    let target_bm = if is_mono { mask_guard.0 } else { color_guard.0 };
    let (w, h) = bitmap_dimensions(target_bm, is_mono)?;
    // SAFETY: Passing `None` creates a memory DC compatible with the screen.
    let hdc = DcGuard(unsafe { CreateCompatibleDC(None) });
    if hdc.0.is_invalid() {
        return Err(AppError::Internal("Không tạo được DC biểu tượng".into()));
    }
    let mut bgra = read_dib_32(hdc.0, target_bm, w, h)?;
    if bgra.chunks_exact(4).all(|px| px[3] == 0) && !mask_guard.0.is_invalid() {
        apply_mask_alpha(hdc.0, mask_guard.0, w, h, &mut bgra);
    }
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Ok((w as u32, h as u32, bgra))
}

/// Formats encoded PNG bytes as a `data:image/png;base64,...` data URL.
pub(crate) fn encode_png_data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", encode_base64(png))
}

fn rgba_to_png_bytes(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, AppError> {
    let mut png = Vec::with_capacity(1024);
    PngEncoder::new(&mut png)
        .write_image(rgba, w, h, ExtendedColorType::Rgba8)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(png)
}

fn rgba_to_png_data_url(w: u32, h: u32, rgba: &[u8]) -> Result<String, AppError> {
    rgba_to_png_bytes(w, h, rgba).map(|png| encode_png_data_url(&png))
}

/// Converts an `HBITMAP` into PNG bytes (up to `max_dim`px) without freeing the handle.
pub(crate) fn hbitmap_to_png_bytes(hbm: HBITMAP, max_dim: i32) -> Option<Vec<u8>> {
    let raw = hbm.0 as isize;
    if hbm.is_invalid() || (-1..=11).contains(&raw) {
        return None;
    }
    let (w, h) = bitmap_dimensions(hbm, false).ok()?;
    if w <= 0 || h <= 0 || w > max_dim || h > max_dim {
        return None;
    }
    // SAFETY: Creates a temporary compatible memory DC; `DcGuard` deletes it on drop.
    let hdc = DcGuard(unsafe { CreateCompatibleDC(None) });
    if hdc.0.is_invalid() {
        return None;
    }
    let mut bgra = read_dib_32(hdc.0, hbm, w, h).ok()?;
    let all_zero_alpha = bgra.chunks_exact(4).all(|px| px[3] == 0);
    for px in bgra.chunks_exact_mut(4) {
        if all_zero_alpha {
            px[3] = 255;
        } else {
            let a = u16::from(px[3]);
            if a > 0 && a < 255 {
                px[0] = ((u16::from(px[0]) * 255) / a).min(255) as u8;
                px[1] = ((u16::from(px[1]) * 255) / a).min(255) as u8;
                px[2] = ((u16::from(px[2]) * 255) / a).min(255) as u8;
            }
        }
        px.swap(0, 2);
    }
    rgba_to_png_bytes(w as u32, h as u32, &bgra).ok()
}

/// Converts a shell-owned `HBITMAP` (`MENUITEMINFOW.hbmpItem`) into a PNG data URL without freeing it.
pub(crate) fn hbitmap_to_png_data_url(hbm: HBITMAP) -> Option<String> {
    hbitmap_to_png_bytes(hbm, 64).map(|png| encode_png_data_url(&png))
}

fn query_shell_icon(target: &str, attrs: u32, use_attrs: bool) -> Option<IconGuard> {
    let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sfi = SHFILEINFOW::default();
    let mut flags = SHGFI_ICON | SHGFI_SMALLICON;
    if use_attrs {
        flags |= SHGFI_USEFILEATTRIBUTES;
    }
    // SAFETY: `wide` is NUL-terminated UTF-16 and `sfi` is valid `SHFILEINFOW` memory.
    let res = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(attrs),
            Some(&raw mut sfi),
            size_of::<SHFILEINFOW>() as u32,
            flags,
        )
    };
    if res == 0 || sfi.hIcon.is_invalid() {
        None
    } else {
        Some(IconGuard(sfi.hIcon))
    }
}

fn extract_icon_for_key(key: &str) -> Result<String, AppError> {
    let guard = if key == "__dir__" {
        query_shell_icon("folder", FILE_ATTRIBUTE_DIRECTORY.0, true)
    } else if let Some(ext) = key.strip_prefix("ext:") {
        let dummy = if ext.is_empty() {
            "file".to_owned()
        } else {
            format!("file.{ext}")
        };
        query_shell_icon(&dummy, FILE_ATTRIBUTE_NORMAL.0, true)
    } else if let Some(path) = key.strip_prefix("path:") {
        query_shell_icon(path, 0, false).or_else(|| {
            let ext = Path::new(path)
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            query_shell_icon(&format!("file.{ext}"), FILE_ATTRIBUTE_NORMAL.0, true)
        })
    } else {
        return Err(AppError::InvalidPath(key.to_owned()));
    };
    let icon = guard.ok_or_else(|| AppError::NotFound(key.to_owned()))?;
    let (w, h, rgba) = hicon_to_rgba(icon.0)?;
    rgba_to_png_data_url(w, h, &rgba)
}

fn partition_cache_hits(
    keys: Vec<String>,
    cache: &Mutex<IconCache>,
) -> (HashMap<String, String>, Vec<String>) {
    let (mut hits, mut misses, mut seen) = (HashMap::new(), Vec::new(), HashSet::new());
    let mut guard = cache.lock().unwrap_or_else(|p| p.into_inner());
    for key in keys {
        if !seen.insert(key.clone()) {
            continue;
        }
        if let Some(cached) = guard.get(&key) {
            hits.insert(key, cached);
        } else {
            misses.push(key);
        }
    }
    (hits, misses)
}

/// Returns PNG data URLs for icon `keys`, reading from LRU cache and extracting misses on STA.
pub async fn get_icons(
    keys: Vec<String>,
    sta: &StaRunner,
    cache: &Mutex<IconCache>,
) -> Result<HashMap<String, String>, AppError> {
    let (mut result, misses) = partition_cache_hits(keys, cache);
    if misses.is_empty() {
        return Ok(result);
    }
    let extracted = sta
        .run_with_timeout("get_icons", Duration::from_secs(5), move || {
            Ok(misses
                .into_iter()
                .filter_map(|k| extract_icon_for_key(&k).ok().map(|u| (k, u)))
                .collect::<Vec<_>>())
        })
        .await?;
    let mut guard = cache.lock().unwrap_or_else(|p| p.into_inner());
    for (key, url) in extracted {
        guard.insert(key.clone(), url.clone());
        result.insert(key, url);
    }
    Ok(result)
}
