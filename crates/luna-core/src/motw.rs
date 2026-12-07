//! Mark of the Web (`Zone.Identifier` NTFS Alternate Data Stream) inspection.

use std::path::Path;

/// Extracts `ZoneId=<n>` from the content of a `:Zone.Identifier` stream.
pub fn parse_zone_id(content: &str) -> Option<u32> {
    for raw in content.lines() {
        let line = raw.trim();
        if let Some((k, v)) = line.split_once('=') {
            if k.trim().eq_ignore_ascii_case("ZoneId") {
                return v.trim().parse::<u32>().ok();
            }
        }
    }
    None
}

/// Reads the NTFS `:Zone.Identifier` ADS for `path` (`3` = Internet, `4` = Restricted).
pub fn zone_id(path: &str) -> Option<u32> {
    if path.is_empty() || path.starts_with("::") {
        return None;
    }
    let ads = format!("{path}:Zone.Identifier");
    let text = std::fs::read_to_string(ads).ok()?;
    parse_zone_id(&text)
}

pub fn is_pdf_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Returns `true` when `path` is a `.pdf` tagged from Internet/Restricted zone (`ZoneId >= 3`)
/// and the user has disabled thumbnails/previews for internet PDFs.
pub fn is_blocked_internet_pdf(path: &str, allow_internet_pdf: bool) -> bool {
    if allow_internet_pdf || !is_pdf_path(path) {
        return false;
    }
    zone_id(path).is_some_and(|z| z >= 3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parses_zone_id_and_blocks_only_internet_pdfs() {
        assert_eq!(parse_zone_id("[ZoneTransfer]\r\nZoneId=3\r\n"), Some(3));
        assert_eq!(parse_zone_id("zoneid = 4\n"), Some(4));
        assert_eq!(parse_zone_id("[ZoneTransfer]\n"), None);

        let dir = tempdir().unwrap();
        let pdf = dir.path().join("doc.pdf");
        std::fs::write(&pdf, b"%PDF-1.4\n").unwrap();
        let pdf_str = pdf.to_string_lossy().into_owned();
        assert!(!is_blocked_internet_pdf(&pdf_str, false));

        // Write real NTFS `:Zone.Identifier` ADS if supported by the temp filesystem.
        let ads = format!("{pdf_str}:Zone.Identifier");
        if std::fs::write(&ads, "[ZoneTransfer]\r\nZoneId=3\r\n").is_ok() {
            assert_eq!(zone_id(&pdf_str), Some(3));
            assert!(is_blocked_internet_pdf(&pdf_str, false));
            assert!(!is_blocked_internet_pdf(&pdf_str, true));
        }

        let png = dir.path().join("pic.png");
        std::fs::write(&png, b"png").unwrap();
        let png_str = png.to_string_lossy().into_owned();
        assert!(!is_blocked_internet_pdf(&png_str, false));
    }
}
