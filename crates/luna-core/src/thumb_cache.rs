//! Persistent LRU binary cache for decoded thumbnails (`%LOCALAPPDATA%\Luna\thumbs\`).
//! Stores opaque thumbnails as JPEG q85 (`LTH3`), transparent ones as QOI (`LTH2`),
//! skips caching sub-5ms decodes, throttles LRU pruning to ~1/32 cap writes, and deletes
//! corrupt or key-mismatching cache entries automatically.

#[path = "thumb_cache_jpeg.rs"]
mod jpeg_mem;
pub use jpeg_mem::encode_jpeg_q85;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::thumbs::{Image, Want};
use crate::{qoi, settings};

const MAGIC_LTH1: &[u8; 4] = b"LTH1";
const MAGIC_LTH2: &[u8; 4] = b"LTH2";
const MAGIC_LTH3: &[u8; 4] = b"LTH3";
const MTIME_REFRESH_SECS: u64 = 3600;

#[derive(Clone, Copy, Debug)]
pub struct ThumbKey<'a> {
    pub path: &'a str,
    pub modified: u64,
    pub file_size: u64,
    pub px: u32,
    pub want: Want,
}

#[derive(Debug)]
pub struct ThumbDiskConfig {
    pub enabled: AtomicBool,
    pub max_bytes: AtomicU64,
    pub pdf_internet_thumbs: AtomicBool,
    pub tracked_bytes: AtomicU64,
    bytes_since_prune: AtomicU64,
    tracked_ready: AtomicBool,
}

impl Default for ThumbDiskConfig {
    fn default() -> Self {
        Self {
            enabled: AtomicBool::new(true),
            max_bytes: AtomicU64::new(1024 * 1024 * 1024),
            pdf_internet_thumbs: AtomicBool::new(false),
            tracked_bytes: AtomicU64::new(0),
            bytes_since_prune: AtomicU64::new(0),
            tracked_ready: AtomicBool::new(false),
        }
    }
}

impl ThumbDiskConfig {
    pub fn new(enabled: bool, max_bytes: u64, pdf_internet_thumbs: bool) -> Self {
        Self {
            enabled: AtomicBool::new(enabled),
            max_bytes: AtomicU64::new(max_bytes),
            pdf_internet_thumbs: AtomicBool::new(pdf_internet_thumbs),
            tracked_bytes: AtomicU64::new(0),
            bytes_since_prune: AtomicU64::new(0),
            tracked_ready: AtomicBool::new(false),
        }
    }

    pub fn with_max_bytes(max_bytes: u64) -> Self {
        Self {
            max_bytes: AtomicU64::new(max_bytes),
            ..Self::default()
        }
    }

    pub fn ensure_tracked(&self, dir: &Path) -> u64 {
        if !self.tracked_ready.swap(true, Ordering::AcqRel) {
            let bytes = total_bytes(dir);
            self.tracked_bytes.store(bytes, Ordering::Release);
            bytes
        } else {
            self.tracked_bytes.load(Ordering::Acquire)
        }
    }

    pub fn set_tracked(&self, bytes: u64) {
        self.tracked_ready.store(true, Ordering::Release);
        self.tracked_bytes.store(bytes, Ordering::Release);
    }

    fn apply_delta(&self, removed: u64, added: u64) -> (u64, u64) {
        let mut cur = self.tracked_bytes.load(Ordering::Acquire);
        loop {
            let next = cur.saturating_sub(removed).saturating_add(added);
            match self.tracked_bytes.compare_exchange_weak(
                cur,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    let since = self
                        .bytes_since_prune
                        .fetch_add(added, Ordering::AcqRel)
                        .saturating_add(added);
                    return (next, since);
                }
                Err(actual) => cur = actual,
            }
        }
    }
}

pub fn default_dir() -> Option<PathBuf> {
    settings::data_dir().map(|d| d.join("thumbs"))
}

pub fn file_stamp(path: &str) -> Option<(u64, u64)> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Some((modified, meta.len()))
}

fn want_tag(want: Want) -> u8 {
    match want {
        Want::Thumb => 1,
        Want::Icon => 2,
    }
}

fn key_hash(path_lower: &str, px: u32, want: Want) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in path_lower.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    for b in px.to_le_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h ^= u64::from(want_tag(want));
    h.wrapping_mul(0x0100_0000_01b3)
}

fn entry_path(dir: &Path, path_lower: &str, px: u32, want: Want) -> PathBuf {
    let h = key_hash(path_lower, px, want);
    dir.join(format!("{h:016x}.bin"))
}

pub fn read_cached(dir: &Path, key: ThumbKey<'_>) -> Option<Image> {
    let path_lower = key.path.to_lowercase();
    let p = entry_path(dir, &path_lower, key.px, key.want);
    let mut f = File::open(&p).ok()?;
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() {
        drop(f);
        let _ = fs::remove_file(&p);
        return None;
    }
    let Some(img) = decode_entry(&buf, key, &path_lower) else {
        drop(f);
        let _ = fs::remove_file(&p);
        return None;
    };
    let stale_mtime = f
        .metadata()
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age >= Duration::from_secs(MTIME_REFRESH_SECS));
    drop(f);
    if stale_mtime {
        let _ = fs::OpenOptions::new()
            .write(true)
            .open(&p)
            .and_then(|file| file.set_modified(SystemTime::now()));
    }
    Some(img)
}

fn decode_entry(buf: &[u8], key: ThumbKey<'_>, path_lower: &str) -> Option<Image> {
    if buf.len() < 37 {
        return None;
    }
    let magic = &buf[..4];
    if magic != MAGIC_LTH1 && magic != MAGIC_LTH2 && magic != MAGIC_LTH3 {
        return None;
    }
    let stored_mod = u64::from_le_bytes(buf[4..12].try_into().ok()?);
    let stored_size = u64::from_le_bytes(buf[12..20].try_into().ok()?);
    let stored_px = u32::from_le_bytes(buf[20..24].try_into().ok()?);
    let stored_want = buf[24];
    let width = u32::from_le_bytes(buf[25..29].try_into().ok()?);
    let height = u32::from_le_bytes(buf[29..33].try_into().ok()?);
    let plen = u32::from_le_bytes(buf[33..37].try_into().ok()?) as usize;
    let p_end = 37usize.checked_add(plen)?;
    if buf.len() < p_end {
        return None;
    }
    let stored_path = std::str::from_utf8(&buf[37..p_end]).ok()?;
    if stored_mod != key.modified
        || stored_size != key.file_size
        || stored_px != key.px
        || stored_want != want_tag(key.want)
        || stored_path != path_lower
    {
        return None;
    }
    let pixels = if magic == MAGIC_LTH3 {
        jpeg_mem::decode_cached_jpeg(&buf[p_end..], width, height)?
    } else if magic == MAGIC_LTH2 {
        let (dw, dh, dec) = qoi::decode_4ch(&buf[p_end..])?;
        if dw != width || dh != height {
            return None;
        }
        dec
    } else {
        let expected_pixels = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if buf.len() != p_end + expected_pixels {
            return None;
        }
        buf[p_end..].to_vec()
    };
    Some(Image {
        width,
        height,
        pixels,
    })
}

pub fn write_cached(dir: &Path, key: ThumbKey<'_>, img: &Image, cfg: &ThumbDiskConfig) {
    let max_bytes = cfg.max_bytes.load(Ordering::Relaxed);
    if max_bytes == 0 {
        return;
    }
    let opaque = img.pixels.chunks_exact(4).all(|px| px[3] == 255);
    let (magic, encoded) = if opaque {
        if let Some(jpg) = jpeg_mem::encode_jpeg_q85(img.width, img.height, &img.pixels) {
            (MAGIC_LTH3, jpg)
        } else if let Some(q) = qoi::encode_4ch(img.width, img.height, &img.pixels) {
            (MAGIC_LTH2, q)
        } else {
            return;
        }
    } else if let Some(q) = qoi::encode_4ch(img.width, img.height, &img.pixels) {
        (MAGIC_LTH2, q)
    } else {
        return;
    };

    let path_lower = key.path.to_lowercase();
    let new_len = (37 + path_lower.len() + encoded.len()) as u64;
    if new_len > max_bytes {
        return;
    }
    let _ = fs::create_dir_all(dir);
    cfg.ensure_tracked(dir);
    let p = entry_path(dir, &path_lower, key.px, key.want);
    let prev_len = fs::metadata(&p).map_or(0, |m| m.len());
    let tmp = p.with_extension("tmp");
    let Ok(mut f) = File::create(&tmp) else {
        return;
    };
    let ok = (|| -> std::io::Result<()> {
        f.write_all(magic)?;
        f.write_all(&key.modified.to_le_bytes())?;
        f.write_all(&key.file_size.to_le_bytes())?;
        f.write_all(&key.px.to_le_bytes())?;
        f.write_all(&[want_tag(key.want)])?;
        f.write_all(&img.width.to_le_bytes())?;
        f.write_all(&img.height.to_le_bytes())?;
        f.write_all(&(path_lower.len() as u32).to_le_bytes())?;
        f.write_all(path_lower.as_bytes())?;
        f.write_all(&encoded)?;
        Ok(())
    })();
    drop(f);
    if ok.is_ok() {
        if fs::rename(&tmp, &p).is_err() {
            let _ = fs::remove_file(&tmp);
            return;
        }
        let (next_total, since_prune) = cfg.apply_delta(prev_len, new_len);
        let prune_step = (max_bytes / 32).max(1);
        if next_total > max_bytes && since_prune >= prune_step {
            cfg.bytes_since_prune.store(0, Ordering::Release);
            enforce_limit(dir, max_bytes, cfg);
        }
    } else {
        let _ = fs::remove_file(&tmp);
    }
}

pub fn total_bytes(dir: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    rd.filter_map(Result::ok)
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("bin"))
        .filter_map(|e| e.metadata().ok().map(|m| m.len()))
        .sum()
}

pub fn clear_dir(dir: &Path) -> std::io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        if p.extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e == "bin" || e == "tmp")
        {
            let _ = fs::remove_file(p);
        }
    }
    Ok(())
}

pub fn enforce_limit(dir: &Path, max_bytes: u64, cfg: &ThumbDiskConfig) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut items = Vec::new();
    let mut total: u64 = 0;
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) != Some("bin") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let len = meta.len();
        let time = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        total = total.saturating_add(len);
        items.push((time, len, p));
    }
    if total <= max_bytes {
        cfg.set_tracked(total);
        return;
    }
    let target = (max_bytes / 10).saturating_mul(9);
    items.sort_by_key(|(time, _, _)| *time);
    for (_, len, p) in items {
        if total <= target {
            break;
        }
        if fs::remove_file(p).is_ok() {
            total = total.saturating_sub(len);
        }
    }
    cfg.set_tracked(total);
}

#[cfg(test)]
#[path = "thumb_cache_tests.rs"]
mod tests;
