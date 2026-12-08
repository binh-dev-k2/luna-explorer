//! Font preview metadata & container unpacking (TTF, OTF, TTC, WOFF, WOFF2) without OS install.

use std::ffi::c_void;
use std::fs::File;
use std::io::Read;

use ttf_parser::{fonts_in_collection, name_id, Face};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory5, DWRITE_CONTAINER_TYPE_WOFF, DWRITE_CONTAINER_TYPE_WOFF2,
    DWRITE_FACTORY_TYPE_SHARED,
};

const MAX_FONT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_UNPACKED_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFaceMeta {
    pub index: u32,
    pub family: String,
    pub style: String,
    pub version: String,
    pub manufacturer: String,
    pub glyph_count: u16,
    pub scripts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontPreview {
    pub path: String,
    pub container: String,
    pub file_size: u64,
    pub sfnt_bytes: Vec<u8>,
    pub faces: Vec<FontFaceMeta>,
    pub selected_face: usize,
}

pub fn is_font_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "ttf" | "otf" | "ttc" | "woff" | "woff2"
    )
}

/// Loads a font file (capped at 16 MB), unpacks WOFF/WOFF2 if needed, and reads all face metadata.
pub fn load_font_preview(path: &str) -> Option<FontPreview> {
    let mut file = File::open(path).ok()?;
    let file_size = file.metadata().ok()?.len();
    if file_size == 0 || file_size > MAX_FONT_BYTES {
        return None;
    }
    let mut raw = Vec::with_capacity(file_size as usize);
    file.read_to_end(&mut raw).ok()?;
    parse_font_bytes(path, file_size, &raw)
}

/// Parses raw TTF/OTF/TTC/WOFF/WOFF2 bytes into unpacked SFNT bytes plus per-face metadata.
pub fn parse_font_bytes(path: &str, file_size: u64, raw: &[u8]) -> Option<FontPreview> {
    let (container, sfnt_bytes) = if raw.starts_with(b"wOFF") {
        let unpacked = unpack_woff_or_dwrite(raw, DWRITE_CONTAINER_TYPE_WOFF)?;
        ("WOFF", unpacked)
    } else if raw.starts_with(b"wOF2") {
        let unpacked = unpack_via_dwrite(raw, DWRITE_CONTAINER_TYPE_WOFF2)?;
        ("WOFF2", unpacked)
    } else if raw.starts_with(b"ttcf") {
        ("TTC Collection", raw.to_vec())
    } else if raw.starts_with(b"OTTO") {
        ("OpenType (OTF)", raw.to_vec())
    } else if raw.starts_with(&[0x00, 0x01, 0x00, 0x00]) || raw.starts_with(b"true") {
        ("TrueType (TTF)", raw.to_vec())
    } else {
        return None;
    };
    let n = fonts_in_collection(&sfnt_bytes).unwrap_or(1).max(1);
    let mut faces = Vec::with_capacity(n as usize);
    for idx in 0..n {
        if let Ok(face) = Face::parse(&sfnt_bytes, idx) {
            faces.push(extract_face_meta(&face, idx));
        }
    }
    if faces.is_empty() {
        return None;
    }
    Some(FontPreview {
        path: path.to_owned(),
        container: container.to_owned(),
        file_size,
        sfnt_bytes,
        faces,
        selected_face: 0,
    })
}

fn name_entry(face: &Face<'_>, id: u16) -> String {
    let mut best: Option<String> = None;
    for rec in face.names() {
        if rec.name_id != id {
            continue;
        }
        if let Some(s) = rec.to_string() {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                continue;
            }
            if rec.language_id == 0x0409 || rec.language_id == 0 {
                return trimmed.to_owned();
            }
            if best.is_none() {
                best = Some(trimmed.to_owned());
            }
        }
    }
    best.unwrap_or_default()
}

fn detect_scripts(face: &Face<'_>) -> Vec<String> {
    let probes: [(&str, &[char]); 8] = [
        ("Latin", &['A', 'Z', 'a', 'z']),
        ("Vietnamese", &['ă', 'â', 'đ', 'ê', 'ô', 'ơ', 'ư', 'ệ']),
        ("Cyrillic", &['А', 'Б', 'Я', 'ж']),
        ("Greek", &['Α', 'Ω', 'α', 'ω']),
        ("Arabic", &['ا', 'ب', 'ت', 'م']),
        ("Hebrew", &['א', 'ב', 'ג', 'ש']),
        ("CJK", &['中', '文', '日', '語']),
        ("Kana", &['あ', 'い', 'ア', 'イ']),
    ];
    let mut out = Vec::new();
    for (label, chars) in probes {
        if chars.iter().all(|&c| face.glyph_index(c).is_some()) {
            out.push(label.to_owned());
        }
    }
    if out.is_empty() {
        out.push("Symbols / Custom".to_owned());
    }
    out
}

fn extract_face_meta(face: &Face<'_>, index: u32) -> FontFaceMeta {
    let family = [
        name_entry(face, name_id::TYPOGRAPHIC_FAMILY),
        name_entry(face, name_id::FAMILY),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_else(|| format!("Face {}", index + 1));
    let style = [
        name_entry(face, name_id::TYPOGRAPHIC_SUBFAMILY),
        name_entry(face, name_id::SUBFAMILY),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_else(|| "Regular".to_owned());
    let version = name_entry(face, name_id::VERSION);
    let manufacturer = [
        name_entry(face, name_id::MANUFACTURER),
        name_entry(face, name_id::DESIGNER),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_default();
    FontFaceMeta {
        index,
        family,
        style,
        version,
        manufacturer,
        glyph_count: face.number_of_glyphs(),
        scripts: detect_scripts(face),
    }
}

fn unpack_woff_or_dwrite(
    raw: &[u8],
    container: windows::Win32::Graphics::DirectWrite::DWRITE_CONTAINER_TYPE,
) -> Option<Vec<u8>> {
    unpack_woff_pure(raw).or_else(|| unpack_via_dwrite(raw, container))
}

/// Pure-Rust WOFF 1.0 unpacker (falls back to DirectWrite on edge cases).
fn unpack_woff_pure(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < 44 || &raw[0..4] != b"wOFF" {
        return None;
    }
    let flavor = &raw[4..8];
    let num_tables = u16::from_be_bytes([raw[12], raw[13]]) as usize;
    let total_sfnt = u32::from_be_bytes([raw[16], raw[17], raw[18], raw[19]]) as usize;
    if num_tables == 0 || total_sfnt as u64 > MAX_UNPACKED_BYTES || raw.len() < 44 + num_tables * 20
    {
        return None;
    }
    let (search_range, entry_sel, range_shift) = sfnt_search_params(num_tables as u16);
    let mut out = Vec::with_capacity(total_sfnt.min(4 * 1024 * 1024));
    out.extend_from_slice(flavor);
    out.extend_from_slice(&(num_tables as u16).to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_sel.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());
    let dir_base = out.len();
    out.resize(dir_base + num_tables * 16, 0);

    for i in 0..num_tables {
        let e = &raw[44 + i * 20..44 + (i + 1) * 20];
        let tag = &e[0..4];
        let off = u32::from_be_bytes([e[4], e[5], e[6], e[7]]) as usize;
        let comp_len = u32::from_be_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let orig_len = u32::from_be_bytes([e[12], e[13], e[14], e[15]]) as usize;
        let checksum = &e[16..20];
        let end = off.checked_add(comp_len)?;
        if end > raw.len() || orig_len as u64 > MAX_UNPACKED_BYTES {
            return None;
        }
        let table_off = out.len() as u32;
        if comp_len < orig_len {
            let dec = flate2::read::ZlibDecoder::new(&raw[off..end]);
            let mut data = Vec::with_capacity(orig_len);
            dec.take(orig_len as u64 + 1).read_to_end(&mut data).ok()?;
            if data.len() != orig_len {
                return None;
            }
            out.extend_from_slice(&data);
        } else if comp_len == orig_len {
            out.extend_from_slice(&raw[off..end]);
        } else {
            return None;
        }
        while out.len() % 4 != 0 {
            out.push(0);
        }
        let rec = &mut out[dir_base + i * 16..dir_base + (i + 1) * 16];
        rec[0..4].copy_from_slice(tag);
        rec[4..8].copy_from_slice(checksum);
        rec[8..12].copy_from_slice(&table_off.to_be_bytes());
        rec[12..16].copy_from_slice(&(orig_len as u32).to_be_bytes());
    }
    Some(out)
}

fn sfnt_search_params(n: u16) -> (u16, u16, u16) {
    let mut pow = 1u16;
    let mut sel = 0u16;
    while pow * 2 <= n {
        pow *= 2;
        sel += 1;
    }
    let sr = pow * 16;
    (sr, sel, n * 16 - sr)
}

fn unpack_via_dwrite(
    raw: &[u8],
    container: windows::Win32::Graphics::DirectWrite::DWRITE_CONTAINER_TYPE,
) -> Option<Vec<u8>> {
    let size = u32::try_from(raw.len()).ok()?;
    // SAFETY: DWriteCreateFactory5 unpacks WOFF/WOFF2 streams cleanly in memory; pointers outlive calls.
    unsafe {
        let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let stream = factory
            .UnpackFontFile(container, raw.as_ptr().cast(), size)
            .ok()?;
        let len = stream.GetFileSize().ok()?;
        if len == 0 || len > MAX_UNPACKED_BYTES {
            return None;
        }
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut ctx: *mut c_void = std::ptr::null_mut();
        stream
            .ReadFileFragment(&raw mut ptr, 0, len, &raw mut ctx)
            .ok()?;
        let slice = std::slice::from_raw_parts(ptr.cast::<u8>(), len as usize);
        let out = slice.to_vec();
        stream.ReleaseFileFragment(ctx);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_real_windows_ttf_and_rejects_corrupt() {
        let segoe = r"C:\Windows\Fonts\segoeui.ttf";
        if std::path::Path::new(segoe).exists() {
            let fp = load_font_preview(segoe).expect("parse segoeui.ttf");
            assert_eq!(fp.container, "TrueType (TTF)");
            assert!(fp.faces[0].glyph_count > 100);
            assert!(!fp.faces[0].family.is_empty());
            assert!(fp.faces[0].scripts.contains(&"Latin".to_owned()));
            assert!(fp.faces[0].scripts.contains(&"Vietnamese".to_owned()));
        }
        assert!(parse_font_bytes("bad.ttf", 4, b"NOPE").is_none());
    }

    #[test]
    fn rejects_invalid_woff_header_cleanly() {
        let mut bad = b"wOFF".to_vec();
        bad.resize(64, 0);
        assert!(unpack_woff_pure(&bad).is_none());
    }
}
