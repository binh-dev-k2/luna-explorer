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
    let Some((_, media_mime)) = classify_media(&ext) else {
        return (403, plain, None, b"Unsupported preview media type".to_vec());
    };
    let mime = media_mime.to_owned();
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

/// Builds a sandboxed HTTP response for `luna-preview`, blocking non-media files with `403`.
pub fn build_preview_response(
    uri: &str,
    range_header: Option<&str>,
) -> Result<tauri::http::Response<Vec<u8>>, tauri::http::Error> {
    let (status, mime, content_range, body) = serve_preview_request(uri, range_header);
    let mut builder = tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Content-Security-Policy", "sandbox")
        .header("Accept-Ranges", "bytes")
        .header("Cache-Control", "no-store");
    if let Some(cr) = content_range {
        builder = builder.header("Content-Range", cr);
    }
    builder.body(body)
}

/// Builds an infallible sandboxed plain-text error response (used for 500 fallback in `lib.rs`).
pub fn build_error_response(status: u16, msg: &str) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", "text/plain")
        .header("Content-Security-Policy", "sandbox")
        .header("Cache-Control", "no-store")
        .body(msg.as_bytes().to_vec())
        .unwrap_or_else(|_| {
            let mut resp = tauri::http::Response::new(msg.as_bytes().to_vec());
            if let Ok(code) = tauri::http::StatusCode::from_u16(status) {
                *resp.status_mut() = code;
            }
            resp
        })
}

#[cfg(test)]
mod tests {
    use super::{
        build_error_response, build_preview_response, parse_byte_range, percent_decode_utf8,
        serve_preview_request,
    };
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    fn preview_uri(path: &Path) -> String {
        format!(
            "http://luna-preview.localhost/?path={}",
            path.to_string_lossy()
                .replace('\\', "%5C")
                .replace(':', "%3A")
        )
    }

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
        let uri = preview_uri(&vid);
        let (status, mime, cr, body) = serve_preview_request(&uri, Some("bytes=2-5"));
        assert_eq!(status, 206);
        assert_eq!(mime, "video/mp4");
        assert_eq!(cr.as_deref(), Some("bytes 2-5/10"));
        assert_eq!(body, b"2345");

        let resp = build_preview_response(&uri, Some("bytes=2-5")).unwrap();
        assert_eq!(resp.status().as_u16(), 206);
        assert_eq!(
            resp.headers()
                .get("Content-Security-Policy")
                .and_then(|v| v.to_str().ok()),
            Some("sandbox")
        );

        let img = dir.path().join("pic.png");
        fs::write(&img, b"\x89PNG\r\n\x1a\n").unwrap();
        let img_resp = build_preview_response(&preview_uri(&img), None).unwrap();
        assert_eq!(img_resp.status().as_u16(), 200);
        assert_eq!(
            img_resp
                .headers()
                .get("Content-Type")
                .and_then(|v| v.to_str().ok()),
            Some("image/png")
        );
        assert_eq!(
            img_resp
                .headers()
                .get("Content-Security-Policy")
                .and_then(|v| v.to_str().ok()),
            Some("sandbox")
        );
    }

    #[test]
    fn rejects_non_media_files_with_403_and_sandbox_csp() {
        let dir = tempdir().unwrap();
        for name in ["secret.txt", "main.rs", "app.exe", "README"] {
            let file = dir.path().join(name);
            fs::write(&file, b"sensitive data").unwrap();
            let resp = build_preview_response(&preview_uri(&file), None).unwrap();
            assert_eq!(
                resp.status().as_u16(),
                403,
                "expected 403 for non-media {name}"
            );
            assert_eq!(
                resp.headers()
                    .get("Content-Security-Policy")
                    .and_then(|v| v.to_str().ok()),
                Some("sandbox")
            );
            assert!(resp.headers().get("Access-Control-Allow-Origin").is_none());
        }

        let err_resp = build_error_response(500, "Internal preview error");
        assert_eq!(err_resp.status().as_u16(), 500);
        assert!(err_resp
            .headers()
            .get("Access-Control-Allow-Origin")
            .is_none());
        assert_eq!(
            err_resp
                .headers()
                .get("Content-Security-Policy")
                .and_then(|v| v.to_str().ok()),
            Some("sandbox")
        );
    }
}
