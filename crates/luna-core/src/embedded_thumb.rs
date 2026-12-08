//! Extracts embedded previews from camera JPEGs (MPF / EXIF IFD1) and TIFF-based RAW files
//! (`ARW`, `NEF`, `CR2`, `DNG`, `ORF`, `RW2`, `PEF`, `SRW`), reading only headers + chosen blob.
//! Selects the smallest preview whose long edge is >= max(needed_px, 320), with EXIF rotation.

use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

#[path = "embedded_thumb_wic.rs"]
mod wic_mem;

pub use wic_mem::decode_bytes_box;
use wic_mem::{
    find_jpeg_exif_orient, parse_jpeg_sof_dims, parse_tiff_hdr, read_u16, read_u32, val_u16,
};

const MIN_EMBEDDED_LONG_EDGE: u32 = 320;
const HEADER_SCAN_CAP: usize = 256 * 1024;
const MAX_PREVIEW_BLOB: u64 = 24 * 1024 * 1024;

pub const RAW_EXTS: [&str; 9] = [
    "arw", "nef", "cr2", "dng", "orf", "rw2", "pef", "srw", "raw",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PreviewCandidate {
    pub offset: u64,
    pub len: u32,
    pub width: u32,
    pub height: u32,
}

impl PreviewCandidate {
    pub fn longest(self) -> u32 {
        self.width.max(self.height)
    }
}

pub fn is_raw_ext(ext_lower: &str) -> bool {
    RAW_EXTS.contains(&ext_lower)
}

/// Attempts to read an embedded preview from a RAW file or camera JPEG (MPF/EXIF preview).
pub fn try_extract_preview(
    path: &str,
    ext_lower: &str,
    max_w: u32,
    max_h: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let mut f = File::open(path).ok()?;
    let file_len = f.metadata().ok()?.len();
    let is_jpeg = matches!(ext_lower, "jpg" | "jpeg" | "jfif");
    let needed = max_w.max(max_h);
    let (orient, mut candidates) = if is_jpeg {
        scan_jpeg_embedded(&mut f, file_len)?
    } else if is_raw_ext(ext_lower) {
        scan_tiff_embedded(&mut f, file_len)?
    } else {
        return None;
    };
    if candidates.is_empty() {
        return None;
    }
    for c in &mut candidates {
        if c.width == 0 || c.height == 0 {
            if let Some((jw, jh)) = probe_jpeg_dims_at(&mut f, c.offset, c.len) {
                c.width = jw;
                c.height = jh;
            }
        }
    }
    let chosen = pick_smallest_candidate(&candidates, needed)?;
    let blob = read_at(&mut f, chosen.offset, chosen.len as usize)?;
    if let Some(res) = crate::jpeg_dc::try_decode_dc_bytes(&blob, max_w, max_h, true) {
        return Some(res);
    }
    let blob_orient = find_jpeg_exif_orient(&blob).unwrap_or(orient);
    let (vis_w, vis_h) = if blob_orient >= 5 {
        (max_h, max_w)
    } else {
        (max_w, max_h)
    };
    let (w, h, px) = decode_bytes_box(&blob, vis_w, vis_h)?;
    Some(crate::jpeg_dc::apply_orientation_bgra(
        w,
        h,
        px,
        blob_orient,
    ))
}

pub(crate) fn pick_smallest_candidate(
    candidates: &[PreviewCandidate],
    needed_px: u32,
) -> Option<PreviewCandidate> {
    let floor = needed_px.max(MIN_EMBEDDED_LONG_EDGE);
    candidates
        .iter()
        .copied()
        .filter(|c| c.len > 0 && c.longest() >= MIN_EMBEDDED_LONG_EDGE && c.longest() >= floor)
        .min_by_key(|c| c.longest())
}

fn read_at(f: &mut File, offset: u64, len: usize) -> Option<Vec<u8>> {
    if len == 0 || len as u64 > MAX_PREVIEW_BLOB {
        return None;
    }
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; len];
    f.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn read_prefix_at(f: &mut File, offset: u64, max_len: usize) -> Vec<u8> {
    if f.seek(SeekFrom::Start(offset)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::with_capacity(max_len);
    let _ = f.take(max_len as u64).read_to_end(&mut buf);
    buf
}

fn scan_jpeg_embedded(f: &mut File, file_len: u64) -> Option<(u8, Vec<PreviewCandidate>)> {
    let hdr = read_prefix_at(f, 0, HEADER_SCAN_CAP.min(file_len as usize));
    if hdr.get(0..2) != Some(&[0xFF, 0xD8]) {
        return None;
    }
    let mut pos = 2usize;
    let mut orient = 1u8;
    let mut out = Vec::new();
    while pos + 4 <= hdr.len() {
        while pos < hdr.len() && hdr[pos] != 0xFF {
            pos += 1;
        }
        while pos < hdr.len() && hdr[pos] == 0xFF {
            pos += 1;
        }
        let marker = *hdr.get(pos)?;
        pos += 1;
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if marker == 0x00 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        let seg_len = usize::from(u16::from_be_bytes([*hdr.get(pos)?, *hdr.get(pos + 1)?]));
        if seg_len < 2 {
            break;
        }
        let seg_end = pos.checked_add(seg_len)?;
        let Some(seg) = hdr.get(pos + 2..seg_end) else {
            break;
        };
        if marker == 0xE1 && seg.starts_with(b"Exif\0\0") {
            let tiff_base = (pos + 2 + 6) as u64;
            let tiff = &seg[6..];
            if let Some(o) = crate::jpeg_dc::parse_exif_orientation(tiff) {
                orient = o;
            }
            collect_slice_ifd1_preview(tiff, tiff_base, &mut out);
        } else if marker == 0xE2 && seg.starts_with(b"MPF\0") {
            let mp_base = (pos + 2 + 4) as u64;
            collect_mpf_candidates(&seg[4..], mp_base, file_len, &mut out);
        }
        pos = seg_end;
    }
    Some((orient, out))
}

fn collect_slice_ifd1_preview(tiff: &[u8], base_file_off: u64, out: &mut Vec<PreviewCandidate>) {
    let Some((le, ifd0)) = parse_tiff_hdr(tiff) else {
        return;
    };
    let count0 = usize::from(read_u16(tiff, ifd0, le).unwrap_or(0));
    let next_pos = ifd0 + 2 + count0 * 12;
    let Some(ifd1) = read_u32(tiff, next_pos, le).and_then(|v| usize::try_from(v).ok()) else {
        return;
    };
    if ifd1 == 0 {
        return;
    }
    let count1 = usize::from(read_u16(tiff, ifd1, le).unwrap_or(0));
    let (mut off, mut len, mut w, mut h) = (0u32, 0u32, 0u32, 0u32);
    for i in 0..count1 {
        let e = ifd1 + 2 + i * 12;
        let Some(tag) = read_u16(tiff, e, le) else {
            break;
        };
        let Some(val) = read_u32(tiff, e + 8, le) else {
            break;
        };
        match tag {
            0x0201 => off = val,
            0x0202 => len = val,
            0x0100 => w = val,
            0x0101 => h = val,
            _ => {}
        }
    }
    if off > 0 && len > 1024 {
        out.push(PreviewCandidate {
            offset: base_file_off + u64::from(off),
            len,
            width: w,
            height: h,
        });
    }
}

fn collect_mpf_candidates(mp: &[u8], mp_base: u64, file_len: u64, out: &mut Vec<PreviewCandidate>) {
    let Some((le, ifd0)) = parse_tiff_hdr(mp) else {
        return;
    };
    let count = usize::from(read_u16(mp, ifd0, le).unwrap_or(0));
    let mut mp_entry_off = None;
    let mut mp_entry_bytes = 0usize;
    for i in 0..count {
        let e = ifd0 + 2 + i * 12;
        let Some(tag) = read_u16(mp, e, le) else {
            break;
        };
        if tag == 0xB002 {
            mp_entry_bytes = read_u32(mp, e + 4, le).unwrap_or(0) as usize;
            mp_entry_off = read_u32(mp, e + 8, le).and_then(|v| usize::try_from(v).ok());
            break;
        }
    }
    let Some(off) = mp_entry_off else { return };
    let n_imgs = (mp_entry_bytes / 16).min(16);
    for idx in 1..n_imgs {
        let base = off + idx * 16;
        let Some(sz) = read_u32(mp, base + 4, le) else {
            break;
        };
        let Some(rel) = read_u32(mp, base + 8, le) else {
            break;
        };
        if rel > 0 && sz > 1024 {
            let abs = mp_base.saturating_add(u64::from(rel));
            if abs.saturating_add(u64::from(sz)) <= file_len {
                out.push(PreviewCandidate {
                    offset: abs,
                    len: sz,
                    width: 0,
                    height: 0,
                });
            }
        }
    }
}

fn scan_tiff_embedded(f: &mut File, file_len: u64) -> Option<(u8, Vec<PreviewCandidate>)> {
    let hdr = read_prefix_at(f, 0, 16);
    let (le, ifd0) = parse_tiff_hdr(&hdr)?;
    let mut orient = 1u8;
    let mut queue = vec![ifd0 as u64];
    let mut visited = HashSet::new();
    let mut out = Vec::new();
    let mut is_first = true;

    while let Some(ifd_off) = queue.pop() {
        if ifd_off == 0 || ifd_off >= file_len || !visited.insert(ifd_off) || visited.len() > 32 {
            continue;
        }
        let buf = read_prefix_at(f, ifd_off, 2 + 128 * 12 + 4);
        let Some(n) = read_u16(&buf, 0, le) else {
            continue;
        };
        let n = usize::from(n).min(128);
        let (mut jpg_off, mut jpg_len) = (0u64, 0u32);
        let (mut strip_off, mut strip_len, mut comp) = (0u64, 0u32, 0u32);
        let (mut w, mut h) = (0u32, 0u32);
        for i in 0..n {
            let e = 2 + i * 12;
            let Some(tag) = read_u16(&buf, e, le) else {
                break;
            };
            let Some(ty) = read_u16(&buf, e + 2, le) else {
                break;
            };
            let Some(cnt) = read_u32(&buf, e + 4, le) else {
                break;
            };
            let Some(val) = read_u32(&buf, e + 8, le) else {
                break;
            };
            match tag {
                0x0100 => {
                    w = if ty == 3 {
                        val_u16(&buf, e + 8, le)
                    } else {
                        val
                    }
                }
                0x0101 => {
                    h = if ty == 3 {
                        val_u16(&buf, e + 8, le)
                    } else {
                        val
                    }
                }
                0x0103 => {
                    comp = if ty == 3 {
                        val_u16(&buf, e + 8, le)
                    } else {
                        val
                    }
                }
                0x0112 if is_first && cnt >= 1 => {
                    let o = val_u16(&buf, e + 8, le);
                    if (1..=8).contains(&o) {
                        orient = o as u8;
                    }
                }
                0x0201 => jpg_off = u64::from(val),
                0x0202 => jpg_len = val,
                0x0111 if cnt == 1 => strip_off = u64::from(val),
                0x0117 if cnt == 1 => strip_len = val,
                0x014A | 0x8769 => {
                    if cnt == 1 && val > 0 {
                        queue.push(u64::from(val));
                    } else if tag == 0x014A && cnt > 1 && cnt <= 16 {
                        let arr = read_prefix_at(f, u64::from(val), cnt as usize * 4);
                        for k in 0..cnt as usize {
                            if let Some(sub) = read_u32(&arr, k * 4, le) {
                                queue.push(u64::from(sub));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        is_first = false;
        if let Some(next) = read_u32(&buf, 2 + n * 12, le) {
            if next > 0 {
                queue.push(u64::from(next));
            }
        }
        if jpg_off > 0 && jpg_len > 1024 && jpg_off + u64::from(jpg_len) <= file_len {
            out.push(PreviewCandidate {
                offset: jpg_off,
                len: jpg_len,
                width: w,
                height: h,
            });
        } else if matches!(comp, 6 | 7)
            && strip_off > 0
            && strip_len > 1024
            && strip_off + u64::from(strip_len) <= file_len
        {
            out.push(PreviewCandidate {
                offset: strip_off,
                len: strip_len,
                width: w,
                height: h,
            });
        }
    }
    Some((orient, out))
}

fn probe_jpeg_dims_at(f: &mut File, offset: u64, len: u32) -> Option<(u32, u32)> {
    let buf = read_prefix_at(f, offset, usize::try_from(len).ok()?.min(64 * 1024));
    parse_jpeg_sof_dims(&buf)
}

#[cfg(test)]
#[path = "embedded_thumb_tests.rs"]
mod tests;
