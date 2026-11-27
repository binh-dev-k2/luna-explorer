use crate::error::AppError;
use crate::model::PreviewData;
use crate::shell::open::strip_extended_prefix;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::time::UNIX_EPOCH;

pub use super::preview_http::{
    build_error_response, build_preview_response, serve_preview_request,
};

const MAX_PREVIEW_LINES: usize = 5000;
const MAX_PREVIEW_BYTES: usize = 512 * 1024;
const MAX_TEXT_SNIFF_SIZE: u64 = 2 * 1024 * 1024;
pub(crate) const MAX_RANGE_CHUNK: u64 = 4 * 1024 * 1024;
const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;

fn modified_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn is_cloud_placeholder(meta: &fs::Metadata) -> bool {
    (meta.file_attributes() & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_OFFLINE)) != 0
}

pub(crate) fn ext_lowercase(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Classifies media extensions into `(media_type, mime)` for image/PDF/video/audio preview.
pub(crate) fn classify_media(ext: &str) -> Option<(&'static str, &'static str)> {
    match ext {
        "png" => Some(("image", "image/png")),
        "jpg" | "jpeg" => Some(("image", "image/jpeg")),
        "gif" => Some(("image", "image/gif")),
        "webp" => Some(("image", "image/webp")),
        "bmp" => Some(("image", "image/bmp")),
        "ico" => Some(("image", "image/x-icon")),
        "svg" => Some(("image", "image/svg+xml")),
        "avif" => Some(("image", "image/avif")),
        "pdf" => Some(("pdf", "application/pdf")),
        "mp4" | "m4v" => Some(("video", "video/mp4")),
        "webm" => Some(("video", "video/webm")),
        "mov" => Some(("video", "video/quicktime")),
        "mp3" => Some(("audio", "audio/mpeg")),
        "wav" => Some(("audio", "audio/wav")),
        "flac" => Some(("audio", "audio/flac")),
        "m4a" => Some(("audio", "audio/mp4")),
        "ogg" => Some(("audio", "audio/ogg")),
        _ => None,
    }
}

fn is_known_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "markdown"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "svelte"
            | "vue"
            | "html"
            | "htm"
            | "css"
            | "scss"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "xml"
            | "csv"
            | "tsv"
            | "log"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "sh"
            | "ps1"
            | "bat"
            | "cmd"
            | "py"
            | "go"
            | "java"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "cs"
            | "php"
            | "sql"
            | "lock"
            | "gitignore"
            | "gitattributes"
    )
}

fn looks_like_text(path: &str, ext: &str, size: u64) -> bool {
    if is_known_text_ext(ext) {
        return true;
    }
    if size > MAX_TEXT_SNIFF_SIZE {
        return false;
    }
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut probe = [0u8; 4096];
    let Ok(n) = f.read(&mut probe) else {
        return false;
    };
    !probe[..n].contains(&0)
}

fn read_text_preview(path: &str, size: u64, modified: i64) -> Result<PreviewData, AppError> {
    let file = File::open(path).map_err(|e| AppError::Internal(e.to_string()))?;
    let mut reader = BufReader::new(file);
    let mut buf = Vec::with_capacity(16 * 1024);
    let mut out = String::new();
    let mut lines = 0usize;
    let mut truncated = false;

    while lines < MAX_PREVIEW_LINES && out.len() < MAX_PREVIEW_BYTES {
        buf.clear();
        let n = reader
            .read_until(b'\n', &mut buf)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        if n == 0 {
            break;
        }
        let chunk = String::from_utf8_lossy(&buf);
        let remaining = MAX_PREVIEW_BYTES - out.len();
        if chunk.len() > remaining {
            let cut = chunk
                .char_indices()
                .map(|(i, _)| i)
                .take_while(|&i| i <= remaining)
                .last()
                .unwrap_or(0);
            out.push_str(&chunk[..cut]);
            lines += 1;
            truncated = true;
            break;
        }
        out.push_str(&chunk);
        lines += 1;
    }
    if !truncated && (lines >= MAX_PREVIEW_LINES || out.len() >= MAX_PREVIEW_BYTES) {
        buf.clear();
        if reader.read_until(b'\n', &mut buf).unwrap_or(0) > 0 {
            truncated = true;
        }
    }

    Ok(PreviewData::Text {
        content: out,
        lines,
        truncated,
        size,
        modified,
    })
}

/// Reads structured preview metadata or first 5000 text lines on a blocking thread.
pub async fn read_preview(path: String) -> Result<PreviewData, AppError> {
    tokio::task::spawn_blocking(move || read_preview_sync(&path))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
}

fn read_preview_sync(raw_path: &str) -> Result<PreviewData, AppError> {
    let clean = strip_extended_prefix(raw_path);
    if clean.trim().is_empty() || clean.contains('\0') {
        return Err(AppError::InvalidPath(raw_path.to_owned()));
    }
    let meta = fs::metadata(&clean).map_err(|e| AppError::Internal(e.to_string()))?;
    let modified = modified_ms(&meta);
    let ext = ext_lowercase(&clean);
    if meta.is_dir() {
        return Ok(PreviewData::Meta {
            is_dir: true,
            size: 0,
            modified,
            ext,
            reason: "directory".to_owned(),
        });
    }
    if is_cloud_placeholder(&meta) {
        return Ok(PreviewData::Meta {
            is_dir: false,
            size: meta.len(),
            modified,
            ext,
            reason: "cloud".to_owned(),
        });
    }
    if let Some((media_type, mime)) = classify_media(&ext) {
        return Ok(PreviewData::Media {
            media_type: media_type.to_owned(),
            path: clean,
            mime: mime.to_owned(),
            size: meta.len(),
            modified,
        });
    }
    if looks_like_text(&clean, &ext, meta.len()) {
        return read_text_preview(&clean, meta.len(), modified);
    }
    Ok(PreviewData::Meta {
        is_dir: false,
        size: meta.len(),
        modified,
        ext,
        reason: "unsupported".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::{classify_media, read_preview_sync, MAX_PREVIEW_LINES};
    use crate::model::PreviewData;
    use std::fmt::Write as _;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn text_preview_truncates_at_5000_lines_and_detects_binary() {
        let dir = tempdir().unwrap();
        let txt = dir.path().join("long.rs");
        let mut content = String::new();
        for i in 0..5050 {
            let _ = writeln!(content, "let x_{i} = {i};");
        }
        fs::write(&txt, content).unwrap();

        match read_preview_sync(txt.to_str().unwrap()).unwrap() {
            PreviewData::Text {
                lines, truncated, ..
            } => {
                assert_eq!(lines, MAX_PREVIEW_LINES);
                assert!(truncated);
            }
            other => panic!("expected Text, got {other:?}"),
        }

        let bin = dir.path().join("blob.bin");
        fs::write(&bin, [0u8, 1, 2, 3, 255]).unwrap();
        match read_preview_sync(bin.to_str().unwrap()).unwrap() {
            PreviewData::Meta { reason, .. } => assert_eq!(reason, "unsupported"),
            other => panic!("expected Meta, got {other:?}"),
        }
        assert_eq!(classify_media("png"), Some(("image", "image/png")));
    }
}
