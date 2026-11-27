use crate::fs::preview::{classify_media, ext_lowercase, is_cloud_placeholder, MAX_RANGE_CHUNK};
use crate::shell::open::strip_extended_prefix;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};

const MAX_FULL_MEDIA_BYTES: u64 = 64 * 1024 * 1024;

/// Percent-decodes UTF-8 URI query parameter strings (`%XX` sequences).
pub(crate) fn percent_decode_utf8(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub(crate) fn parse_byte_range(header: &str, total: u64) -> Option<(u64, u64)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (s_str, e_str) = first.split_once('-')?;
    if total == 0 || s_str.is_empty() {
        return None;
    }
    let start = s_str.parse::<u64>().ok()?;
    if start >= total {
        return None;
    }
    let raw_end = if e_str.is_empty() {
        start.saturating_add(MAX_RANGE_CHUNK - 1)
    } else {
        e_str.parse::<u64>().ok()?.max(start)
    };
    let capped_end = raw_end
        .min(start.saturating_add(MAX_RANGE_CHUNK - 1))
        .min(total - 1);
    Some((start, capped_end))
}

fn extract_query_path(uri: &str) -> Option<String> {
    let query = uri.split_once('?')?.1;
    for pair in query.split('&') {
        if let Some(val) = pair.strip_prefix("path=") {
            return percent_decode_utf8(val);
        }
    }
    None
}

/// Serves local media/PDF bytes for the `luna-preview` custom URI protocol with HTTP Range support.
pub fn serve_preview_request(
    uri: &str,
    range_header: Option<&str>,
) -> (u16, String, Option<String>, Vec<u8>) {
    let plain = "text/plain".to_owned();
    let Some(raw_path) = extract_query_path(uri) else {
        return (400, plain, None, b"Missing path".to_vec());
    };
    let clean = strip_extended_prefix(&raw_path);
    if clean.trim().is_empty() || clean.contains('\0') {
        return (400, plain, None, b"Invalid path".to_vec());
    }
    let Ok(meta) = fs::metadata(&clean) else {
        return (404, plain, None, b"Not found".to_vec());
    };
    if meta.is_dir() {
        return (403, plain, None, b"Directory".to_vec());
    }
    if is_cloud_placeholder(&meta) {
        return (423, plain, None, b"Cloud placeholder".to_vec());
    }
    let ext = ext_lowercase(&clean);
    let mime = classify_media(&ext)
        .map(|(_, m)| m)
        .unwrap_or("application/octet-stream")
        .to_owned();
    let total = meta.len();

    if let Some(range) = range_header {
        let Some((start, end)) = parse_byte_range(range, total) else {
            return (416, plain, Some(format!("bytes */{total}")), Vec::new());
        };
        let len = (end - start + 1) as usize;
        let Ok(mut file) = File::open(&clean) else {
            return (500, plain, None, b"Read failed".to_vec());
        };
        if file.seek(SeekFrom::Start(start)).is_err() {
            return (500, plain, None, b"Seek failed".to_vec());
        }
        let mut buf = vec![0u8; len];
        if file.read_exact(&mut buf).is_err() {
            return (500, plain, None, b"Read slice failed".to_vec());
        }
        return (206, mime, Some(format!("bytes {start}-{end}/{total}")), buf);
    }

    if total > MAX_FULL_MEDIA_BYTES {
        return (413, plain, None, b"Media too large".to_vec());
    }
    match fs::read(&clean) {
        Ok(bytes) => (200, mime, None, bytes),
        Err(_) => (500, plain, None, b"Read failed".to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_byte_range, percent_decode_utf8, serve_preview_request};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn decodes_paths_and_serves_byte_ranges() {
        assert_eq!(
            percent_decode_utf8("C%3A%5C%E1%BA%A3nh.png").as_deref(),
            Some("C:\\ảnh.png")
        );
        assert_eq!(parse_byte_range("bytes=0-1023", 4096), Some((0, 1023)));
        assert_eq!(parse_byte_range("bytes=100-", 500), Some((100, 499)));

        let dir = tempdir().unwrap();
        let vid = dir.path().join("clip.mp4");
        fs::write(&vid, b"0123456789").unwrap();
        let uri = format!(
            "http://luna-preview.localhost/?path={}",
            vid.to_string_lossy()
                .replace('\\', "%5C")
                .replace(':', "%3A")
        );
        let (status, mime, cr, body) = serve_preview_request(&uri, Some("bytes=2-5"));
        assert_eq!(status, 206);
        assert_eq!(mime, "video/mp4");
        assert_eq!(cr.as_deref(), Some("bytes 2-5/10"));
        assert_eq!(body, b"2345");
    }
}
