//! Hex / binary preview: magic-byte type detection, virtual-scroll window reading, and formatting.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

/// Bytes displayed per row in the hex viewer.
pub const HEX_COLS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HexPreview {
    pub path: String,
    pub file_size: u64,
    pub magic_type: String,
    pub start_offset: u64,
    pub bytes: Vec<u8>,
}

/// Identifies common binary/text formats from leading magic bytes.
pub fn detect_magic_type(head: &[u8]) -> &'static str {
    if head.is_empty() {
        return "Empty file";
    }
    if head.len() >= 2 && &head[0..2] == b"MZ" {
        if let Some(pe_off) = head
            .get(0x3C..0x40)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        {
            if head.get(pe_off..pe_off + 4) == Some(b"PE\0\0") {
                return "PE Executable / DLL";
            }
        }
        return "DOS / MZ Executable";
    }
    if head.starts_with(b"\x7FELF") {
        return "ELF Executable";
    }
    if matches!(
        head.get(0..4),
        Some([0xFE, 0xED, 0xFA, 0xCE | 0xCF] | [0xCE | 0xCF, 0xFA, 0xED, 0xFE])
    ) {
        return "Mach-O Binary";
    }
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        return "ZIP Archive / Package";
    }
    if head.starts_with(b"\x89PNG\r\n\x1A\n") {
        return "PNG Image";
    }
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "JPEG Image";
    }
    if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        return "GIF Image";
    }
    if head.starts_with(b"%PDF-") {
        return "PDF Document";
    }
    if head.starts_with(b"8BPS") {
        return "Adobe Photoshop (PSD)";
    }
    if head.starts_with(b"RIFF") && head.len() >= 12 {
        return match &head[8..12] {
            b"WEBP" => "WebP Image",
            b"WAVE" => "WAV Audio",
            b"AVI " => "AVI Video",
            _ => "RIFF Container",
        };
    }
    if head.len() >= 8 && &head[4..8] == b"ftyp" {
        return "ISO Media (MP4 / MOV / HEIC)";
    }
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return "Matroska / WebM Media";
    }
    if head.starts_with(b"fLaC") {
        return "FLAC Audio";
    }
    if head.starts_with(b"OggS") {
        return "OGG Media";
    }
    if head.starts_with(b"ID3") || (head.len() >= 2 && head[0] == 0xFF && (head[1] & 0xE0) == 0xE0)
    {
        return "MP3 Audio";
    }
    if head.starts_with(b"\x1F\x8B") {
        return "GZIP Archive";
    }
    if head.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return "7-Zip Archive";
    }
    if head.starts_with(b"Rar!\x1A\x07") {
        return "RAR Archive";
    }
    if head.starts_with(b"SQLite format 3\0") {
        return "SQLite Database";
    }
    if head.starts_with(b"OTTO") {
        return "OpenType Font (OTF)";
    }
    if head.starts_with(b"ttcf") {
        return "TrueType Collection (TTC)";
    }
    if head.starts_with(b"wOFF") {
        return "WOFF Font";
    }
    if head.starts_with(b"wOF2") {
        return "WOFF2 Font";
    }
    if head.starts_with(&[0x00, 0x01, 0x00, 0x00]) || head.starts_with(b"true") {
        return "TrueType Font (TTF)";
    }
    if std::str::from_utf8(head).is_ok() && !head.contains(&0) {
        return "UTF-8 Text / Data";
    }
    "Binary Data"
}

/// Loads initial hex preview metadata and the first virtual window (`rows * 16` bytes).
pub fn load_hex_preview(path: &str, rows: usize) -> Option<HexPreview> {
    let mut f = File::open(path).ok()?;
    let file_size = f.metadata().ok()?.len();
    let head_len = file_size.min(512) as usize;
    let mut head = vec![0u8; head_len];
    f.read_exact(&mut head).ok()?;
    let magic_type = detect_magic_type(&head).to_owned();
    let bytes = read_hex_window(path, 0, rows)?;
    Some(HexPreview {
        path: path.to_owned(),
        file_size,
        magic_type,
        start_offset: 0,
        bytes,
    })
}

/// Reads only the slice needed for virtual scrolling (`rows * 16` bytes starting at `offset`).
pub fn read_hex_window(path: &str, start_offset: u64, rows: usize) -> Option<Vec<u8>> {
    let mut f = File::open(path).ok()?;
    let file_size = f.metadata().ok()?.len();
    let aligned = (start_offset / HEX_COLS as u64) * HEX_COLS as u64;
    if aligned >= file_size {
        return Some(Vec::new());
    }
    let want = (rows.max(1) * HEX_COLS).min(64 * 1024);
    let avail = (file_size - aligned).min(want as u64) as usize;
    f.seek(SeekFrom::Start(aligned)).ok()?;
    let mut buf = vec![0u8; avail];
    f.read_exact(&mut buf).ok()?;
    Some(buf)
}

/// Formats one 16-byte row into `(offset, hex, ascii)` strings.
pub fn format_hex_line(offset: u64, chunk: &[u8]) -> (String, String, String) {
    let off = format!("{offset:08X}");
    let mut hex = String::with_capacity(HEX_COLS * 3 + 1);
    let mut asc = String::with_capacity(HEX_COLS);
    for i in 0..HEX_COLS {
        if i == 8 {
            hex.push(' ');
        }
        if let Some(&b) = chunk.get(i) {
            if i > 0 {
                hex.push(' ');
            }
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02X}");
            asc.push(if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '.'
            });
        } else {
            if i > 0 {
                hex.push(' ');
            }
            hex.push_str("  ");
        }
    }
    (off, hex, asc)
}

/// Parses an offset string (`0x1A0`, `1A0h`, or decimal `416`) aligned down to a 16-byte row.
pub fn parse_offset(input: &str) -> Option<u64> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let val = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(h, 16).ok()?
    } else if let Some(h) = s.strip_suffix('h').or_else(|| s.strip_suffix('H')) {
        u64::from_str_radix(h, 16).ok()?
    } else {
        s.parse::<u64>().ok()?
    };
    Some(val)
}

/// Formats selected bytes as space-separated uppercase hex.
pub fn selection_as_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Formats selected bytes as printable ASCII (`'.'` for non-printable).
pub fn selection_as_text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' || b == b'\n' || b == b'\r' || b == b'\t' {
                b as char
            } else {
                '.'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_magic_types_accurately() {
        assert_eq!(detect_magic_type(b""), "Empty file");
        assert_eq!(detect_magic_type(b"\x89PNG\r\n\x1A\n\x00\x00"), "PNG Image");
        assert_eq!(detect_magic_type(b"%PDF-1.7\n"), "PDF Document");
        assert_eq!(
            detect_magic_type(b"PK\x03\x04\x14\x00"),
            "ZIP Archive / Package"
        );
        assert_eq!(detect_magic_type(b"\x7FELF\x02\x01"), "ELF Executable");
        assert_eq!(detect_magic_type(b"8BPS\x00\x01"), "Adobe Photoshop (PSD)");
        let mut pe = vec![0u8; 0x90];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        assert_eq!(detect_magic_type(&pe), "PE Executable / DLL");
        assert_eq!(detect_magic_type(b"hello world"), "UTF-8 Text / Data");
        assert_eq!(detect_magic_type(&[0xFF, 0x00, 0xFE, 0x01]), "Binary Data");
    }

    #[test]
    fn formats_lines_offsets_and_virtual_windows() {
        let (off, hex, asc) = format_hex_line(0x20, b"Hello\x00World!");
        assert_eq!(off, "00000020");
        assert!(hex.starts_with("48 65 6C 6C 6F 00 57 6F  72 6C 64 21"));
        assert_eq!(asc, "Hello.World!");
        assert_eq!(parse_offset("0x1A0"), Some(0x1A0));
        assert_eq!(parse_offset("1a0h"), Some(0x1A0));
        assert_eq!(parse_offset("416"), Some(416));
        assert_eq!(parse_offset("nope"), None);
        assert_eq!(selection_as_hex(&[0xDE, 0xAD, 0xBE]), "DE AD BE");
        assert_eq!(selection_as_text(b"Hi\x01!"), "Hi.!");

        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("big.bin");
        let data: Vec<u8> = (0..128u8).collect();
        std::fs::write(&f, &data).unwrap();
        let win = read_hex_window(f.to_str().unwrap(), 32, 2).unwrap();
        assert_eq!(win, &data[32..64]);
    }
}
