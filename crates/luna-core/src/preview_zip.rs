//! ZIP/JAR/APK/DOCX preview: tree summary + safe in-memory extraction of text/image entries.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use flate2::read::DeflateDecoder;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeMedianCut,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::SHCreateMemStream;

use crate::zip_vfs::{read_records, sanitize_entry_path, ZipRecord};

const MAX_INLINE_TEXT: u64 = 1024 * 1024;
const MAX_INLINE_IMAGE: u64 = 12 * 1024 * 1024;
const MAX_RATIO: u64 = 100;
const LFH_SIG: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];

#[derive(Clone, Debug, PartialEq)]
pub struct ZipPreview {
    pub path: String,
    pub total_items: usize,
    pub files: usize,
    pub dirs: usize,
    pub total_uncompressed: u64,
    pub total_compressed: u64,
    pub ratio_pct: f32,
    pub items: Vec<ZipRecord>,
    pub selected: Option<String>,
    pub inner_preview: Option<Box<ZipInner>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZipInner {
    Text(String),
    Image {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    },
    Error(String),
}

pub fn is_zip_preview_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "zip" | "jar" | "apk" | "docx" | "xlsx" | "pptx"
    )
}

/// Parses ZIP Central Directory into a structured tree summary (with Zip Slip & Zip Bomb guards).
pub fn load_zip_preview(path: &str) -> Result<ZipPreview, String> {
    let mut records = read_records(path).map_err(|e| e.to_string())?;
    records.sort_by(|a, b| {
        a.path
            .to_ascii_lowercase()
            .cmp(&b.path.to_ascii_lowercase())
    });
    let mut files = 0usize;
    let mut dirs = 0usize;
    let mut uncomp = 0u64;
    let mut comp = 0u64;
    for r in &records {
        if r.is_dir {
            dirs += 1;
        } else {
            files += 1;
            uncomp = uncomp.saturating_add(r.size);
            comp = comp.saturating_add(r.compressed);
        }
    }
    let ratio_pct = if uncomp > 0 {
        ((1.0 - (comp as f64 / uncomp as f64)) * 100.0).clamp(0.0, 99.9) as f32
    } else {
        0.0
    };
    Ok(ZipPreview {
        path: path.to_owned(),
        total_items: records.len(),
        files,
        dirs,
        total_uncompressed: uncomp,
        total_compressed: comp,
        ratio_pct,
        items: records,
        selected: None,
        inner_preview: None,
    })
}

/// Safely locates `inner_path` inside `zip_path` and decompresses it into memory (Stored/Deflate).
pub fn extract_entry_bytes(
    zip_path: &str,
    inner_path: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    let (wanted, is_dir) =
        sanitize_entry_path(inner_path).ok_or_else(|| "Invalid archive entry path".to_owned())?;
    if is_dir {
        return Err("Selected entry is a folder".to_owned());
    }
    let records = read_records(zip_path).map_err(|e| e.to_string())?;
    let rec = records
        .iter()
        .find(|r| !r.is_dir && r.path == wanted)
        .ok_or_else(|| "Archive entry not found".to_owned())?;
    if rec.size > max_bytes {
        return Err("Entry exceeds in-memory preview size limit".to_owned());
    }
    if rec.compressed > 0 && rec.size > 1024 * 1024 && rec.size / rec.compressed > MAX_RATIO {
        return Err("Suspicious compression ratio blocked".to_owned());
    }
    let mut file = File::open(zip_path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let cd_meta = locate_cd_record(&mut file, len, &wanted)?;
    let lfh_off = cd_meta.0;
    if lfh_off + 30 > len {
        return Err("Corrupt local file header".to_owned());
    }
    file.seek(SeekFrom::Start(lfh_off))
        .map_err(|e| e.to_string())?;
    let mut lfh = [0u8; 30];
    file.read_exact(&mut lfh).map_err(|e| e.to_string())?;
    if lfh[0..4] != LFH_SIG {
        return Err("Invalid local file header".to_owned());
    }
    let method = cd_meta.1;
    let name_len = u64::from(u16::from_le_bytes([lfh[26], lfh[27]]));
    let extra_len = u64::from(u16::from_le_bytes([lfh[28], lfh[29]]));
    let data_off = lfh_off + 30 + name_len + extra_len;
    if data_off.saturating_add(rec.compressed) > len {
        return Err("Truncated archive entry payload".to_owned());
    }
    file.seek(SeekFrom::Start(data_off))
        .map_err(|e| e.to_string())?;
    let limited = file.take(rec.compressed);
    let mut out = Vec::with_capacity((rec.size as usize).min(256 * 1024));
    match method {
        0 => {
            limited
                .take(max_bytes + 1)
                .read_to_end(&mut out)
                .map_err(|e| e.to_string())?;
        }
        8 => {
            let dec = DeflateDecoder::new(limited);
            dec.take(max_bytes + 1)
                .read_to_end(&mut out)
                .map_err(|e| e.to_string())?;
        }
        m => return Err(format!("Unsupported compression method ({m})")),
    }
    if out.len() as u64 > max_bytes {
        return Err("Entry exceeded uncompressed safety limit".to_owned());
    }
    Ok(out)
}

/// Previews a single ZIP entry (image or UTF-8 text) strictly in memory.
pub fn preview_zip_entry(zip_path: &str, inner_path: &str, max_px: u32) -> ZipInner {
    let ext = std::path::Path::new(inner_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if crate::preview::kind_of(&ext) == crate::preview::Kind::Image {
        let bytes = match extract_entry_bytes(zip_path, inner_path, MAX_INLINE_IMAGE) {
            Ok(b) => b,
            Err(e) => return ZipInner::Error(e),
        };
        return match decode_image_bytes(&bytes, max_px) {
            Some((width, height, pixels)) => ZipInner::Image {
                width,
                height,
                pixels,
            },
            None => ZipInner::Error("Unable to decode image inside archive".to_owned()),
        };
    }
    let bytes = match extract_entry_bytes(zip_path, inner_path, MAX_INLINE_TEXT) {
        Ok(b) => b,
        Err(e) => return ZipInner::Error(e),
    };
    if bytes.contains(&0) {
        let magic = crate::preview_hex::detect_magic_type(&bytes);
        return ZipInner::Text(format!(
            "[{magic} — {} bytes]\n{}",
            bytes.len(),
            crate::preview_hex::selection_as_hex(&bytes[..bytes.len().min(64)])
        ));
    }
    ZipInner::Text(String::from_utf8_lossy(&bytes).replace("\r\n", "\n"))
}

fn locate_cd_record(file: &mut File, len: u64, target: &str) -> Result<(u64, u16), String> {
    let tail_len = len.min(65_557) as usize;
    file.seek(SeekFrom::Start(len - tail_len as u64))
        .map_err(|e| e.to_string())?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail).map_err(|e| e.to_string())?;
    let eocd_rel = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|&i| {
            tail[i..i + 4] == [0x50, 0x4B, 0x05, 0x06]
                && i + 22 + u16::from_le_bytes([tail[i + 20], tail[i + 21]]) as usize == tail.len()
        })
        .ok_or_else(|| "Invalid EOCD".to_owned())?;
    let eocd = &tail[eocd_rel..];
    let cd_size = u64::from(u32::from_le_bytes(eocd[12..16].try_into().unwrap()));
    let cd_off = u64::from(u32::from_le_bytes(eocd[16..20].try_into().unwrap()));
    let (cd_off, cd_size) = if cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF {
        let eocd_abs = len - tail_len as u64 + eocd_rel as u64;
        if eocd_abs < 20 {
            return Err("Corrupt ZIP64 locator".to_owned());
        }
        file.seek(SeekFrom::Start(eocd_abs - 20))
            .map_err(|e| e.to_string())?;
        let mut loc = [0u8; 20];
        file.read_exact(&mut loc).map_err(|e| e.to_string())?;
        let z64_off = u64::from_le_bytes(loc[8..16].try_into().unwrap());
        file.seek(SeekFrom::Start(z64_off))
            .map_err(|e| e.to_string())?;
        let mut z64 = [0u8; 56];
        file.read_exact(&mut z64).map_err(|e| e.to_string())?;
        (
            u64::from_le_bytes(z64[48..56].try_into().unwrap()),
            u64::from_le_bytes(z64[40..48].try_into().unwrap()),
        )
    } else {
        (cd_off, cd_size)
    };
    if cd_off.saturating_add(cd_size) > len || cd_size > 64 * 1024 * 1024 {
        return Err("Corrupt Central Directory bounds".to_owned());
    }
    file.seek(SeekFrom::Start(cd_off))
        .map_err(|e| e.to_string())?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd).map_err(|e| e.to_string())?;
    let mut off = 0usize;
    while off + 46 <= cd.len() {
        if cd[off..off + 4] != [0x50, 0x4B, 0x01, 0x02] {
            break;
        }
        let method = u16::from_le_bytes([cd[off + 10], cd[off + 11]]);
        let name_len = u16::from_le_bytes([cd[off + 28], cd[off + 29]]) as usize;
        let extra_len = u16::from_le_bytes([cd[off + 30], cd[off + 31]]) as usize;
        let cmt_len = u16::from_le_bytes([cd[off + 32], cd[off + 33]]) as usize;
        let lfh32 = u64::from(u32::from_le_bytes(
            cd[off + 42..off + 46].try_into().unwrap(),
        ));
        let next = off + 46 + name_len + extra_len + cmt_len;
        if next > cd.len() {
            break;
        }
        let raw_name = String::from_utf8_lossy(&cd[off + 46..off + 46 + name_len]).into_owned();
        let extra = &cd[off + 46 + name_len..off + 46 + name_len + extra_len];
        let lfh = if lfh32 == 0xFFFF_FFFF {
            read_zip64_offset(extra, &cd[off + 20..off + 28]).unwrap_or(lfh32)
        } else {
            lfh32
        };
        if sanitize_entry_path(&raw_name).is_some_and(|(p, _)| p == target) {
            return Ok((lfh, method));
        }
        off = next;
    }
    Err("Entry header missing".to_owned())
}

fn read_zip64_offset(extra: &[u8], sizes32: &[u8]) -> Option<u64> {
    let comp32 = u32::from_le_bytes(sizes32[0..4].try_into().ok()?);
    let uncomp32 = u32::from_le_bytes(sizes32[4..8].try_into().ok()?);
    let mut off = 0usize;
    while off + 4 <= extra.len() {
        let id = u16::from_le_bytes([extra[off], extra[off + 1]]);
        let sz = u16::from_le_bytes([extra[off + 2], extra[off + 3]]) as usize;
        off += 4;
        if off + sz > extra.len() {
            break;
        }
        if id == 0x0001 {
            let mut p = 0usize;
            if uncomp32 == 0xFFFF_FFFF {
                p += 8;
            }
            if comp32 == 0xFFFF_FFFF {
                p += 8;
            }
            if p + 8 <= sz {
                return Some(u64::from_le_bytes(
                    extra[off + p..off + p + 8].try_into().unwrap(),
                ));
            }
        }
        off += sz;
    }
    None
}

fn decode_image_bytes(bytes: &[u8], max_px: u32) -> Option<(u32, u32, Vec<u8>)> {
    // SAFETY: Creates an in-memory IStream over `bytes` and decodes via WIC on a COM thread.
    unsafe {
        let stream = SHCreateMemStream(Some(bytes))?;
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&raw mut w, &raw mut h).ok()?;
        let (tw, th) = crate::preview::fit_box(w, h, max_px, max_px);
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, tw, th, WICBitmapInterpolationModeFant)
            .ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
        .ok()?;
        let stride = tw * 4;
        let mut pixels = vec![0u8; (stride * th) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut pixels)
            .ok()?;
        Some((tw, th, pixels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn build_test_zip(name: &str, payload: &[u8], deflate: bool) -> Vec<u8> {
        let (method, comp) = if deflate {
            let mut enc =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(payload).unwrap();
            (8u16, enc.finish().unwrap())
        } else {
            (0u16, payload.to_vec())
        };
        let nb = name.as_bytes();
        let mut out = Vec::new();
        out.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00");
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(&comp);
        let cd_off = out.len() as u32;
        out.extend_from_slice(b"PK\x01\x02\x14\x00\x14\x00\x00\x00");
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&[0; 16]);
        out.extend_from_slice(nb);
        let cd_sz = out.len() as u32 - cd_off;
        out.extend_from_slice(b"PK\x05\x06\x00\x00\x00\x00\x01\x00\x01\x00");
        out.extend_from_slice(&cd_sz.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn summarizes_and_extracts_deflated_entries_and_blocks_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("pack.zip");
        std::fs::write(&z, build_test_zip("docs/readme.txt", b"hello zip!", true)).unwrap();
        let summary = load_zip_preview(z.to_str().unwrap()).unwrap();
        assert_eq!(summary.files, 1);
        assert_eq!(summary.total_uncompressed, 10);
        let data = extract_entry_bytes(z.to_str().unwrap(), "docs/readme.txt", 1024).unwrap();
        assert_eq!(data, b"hello zip!");
        assert!(extract_entry_bytes(z.to_str().unwrap(), "../evil", 1024).is_err());
        assert!(extract_entry_bytes(z.to_str().unwrap(), "docs/readme.txt", 4).is_err());
    }
}
