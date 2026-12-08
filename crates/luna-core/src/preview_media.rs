//! Audio/video extension matching and shell metadata extraction (tags, duration, bitrate, cover).

use windows::core::PCWSTR;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_Audio_EncodingBitrate, PKEY_Media_Duration, PKEY_Music_AlbumTitle, PKEY_Music_Artist,
    PKEY_Title,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, GETPROPERTYSTOREFLAGS, GPS_DEFAULT,
};
use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};

use crate::path::to_wide_z;
use crate::thumbs::{fetch_box, Want};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Video,
    Audio,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioMeta {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub bitrate_kbps: u32,
    pub cover: Option<(u32, u32, Vec<u8>)>,
}

pub fn media_kind(ext: &str) -> Option<MediaKind> {
    match ext.to_ascii_lowercase().as_str() {
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "mpg" | "mpeg" | "3gp" | "ts" => {
            Some(MediaKind::Video)
        }
        "mp3" | "m4a" | "flac" | "wav" | "ogg" | "aac" | "wma" | "opus" => Some(MediaKind::Audio),
        _ => None,
    }
}

/// Reads shell metadata (`Title`, `Artist`, `Album`, `Duration`, `Bitrate`) and album art.
pub fn load_audio_meta(path: &str, cover_px: u32) -> AudioMeta {
    let fallback_title = std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_owned();
    let (title, artist, album, duration_ms, bitrate_kbps) =
        read_shell_props(path).unwrap_or_default();
    let cover =
        fetch_box(path, cover_px, cover_px, Want::Thumb).map(|i| (i.width, i.height, i.pixels));
    AudioMeta {
        path: path.to_owned(),
        title: if title.is_empty() {
            fallback_title
        } else {
            title
        },
        artist,
        album,
        duration_ms,
        bitrate_kbps,
        cover,
    }
}

fn read_shell_props(path: &str) -> Option<(String, String, String, u64, u32)> {
    let wide = to_wide_z(path);
    // SAFETY: Shell item + read-only property store on a COM thread; PROPVARIANTs cleared cleanly.
    unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let store: IPropertyStore = item
            .GetPropertyStore(GETPROPERTYSTOREFLAGS(GPS_DEFAULT.0))
            .ok()?;
        let title = prop_string(&store, &PKEY_Title);
        let artist = prop_string(&store, &PKEY_Music_Artist);
        let album = prop_string(&store, &PKEY_Music_AlbumTitle);
        let duration_100ns = prop_u64(&store, &PKEY_Media_Duration);
        let bitrate_bps = prop_u64(&store, &PKEY_Audio_EncodingBitrate);
        let _ = DeleteObject(Default::default());
        Some((
            title,
            artist,
            album,
            duration_100ns / 10_000,
            (bitrate_bps / 1000) as u32,
        ))
    }
}

unsafe fn prop_string(store: &IPropertyStore, key: *const PROPERTYKEY) -> String {
    let Ok(mut pv) = store.GetValue(key) else {
        return String::new();
    };
    let s = windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc(&raw const pv)
        .ok()
        .map(|p| {
            let out = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.as_ptr().cast()));
            out
        })
        .unwrap_or_default();
    let _ = PropVariantClear(&raw mut pv);
    s
}

unsafe fn prop_u64(store: &IPropertyStore, key: *const PROPERTYKEY) -> u64 {
    let Ok(mut pv) = store.GetValue(key) else {
        return 0;
    };
    let val = windows::Win32::System::Com::StructuredStorage::PropVariantToUInt64WithDefault(
        &raw const pv,
        0,
    );
    let _ = PropVariantClear(&raw mut pv);
    val
}

pub fn format_time_secs(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_media_and_formats_duration() {
        assert_eq!(media_kind("mp4"), Some(MediaKind::Video));
        assert_eq!(media_kind("WEBM"), Some(MediaKind::Video));
        assert_eq!(media_kind("flac"), Some(MediaKind::Audio));
        assert_eq!(media_kind("txt"), None);
        assert_eq!(format_time_secs(65.9), "01:05");
        assert_eq!(format_time_secs(3661.0), "1:01:01");
    }
}
