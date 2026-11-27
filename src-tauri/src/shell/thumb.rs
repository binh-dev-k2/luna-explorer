use crate::error::AppError;
use crate::fs::list::to_wide_z;
use crate::shell::icon::{encode_png_data_url, hbitmap_to_png_bytes};
use crate::shell::open::strip_extended_prefix;
use crate::shell::sta::ComGuard;
use crossbeam_channel::{unbounded, Receiver, Sender};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use tokio::sync::oneshot;
use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{DeleteObject, HBITMAP, HGDIOBJ};
use windows::Win32::Storage::FileSystem::{
    GetFileAttributesW, FILE_ATTRIBUTE_OFFLINE, INVALID_FILE_ATTRIBUTES,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_INCACHEONLY,
    SIIGBF_THUMBNAILONLY,
};

const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS_U32: u32 = 0x0040_0000;
const DEFAULT_WORKERS: usize = 4;

struct OwnedBitmapGuard(HBITMAP);

impl Drop for OwnedBitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was allocated by `IShellItemImageFactory::GetImage`.
            let _ = unsafe { DeleteObject(HGDIOBJ(self.0 .0)) };
        }
    }
}

struct ThumbJob {
    path: String,
    thumb_size: u32,
    cache_path: PathBuf,
    reply: oneshot::Sender<Result<Option<String>, AppError>>,
}

/// Multi-worker STA COM pool extracting thumbnails via `IShellItemImageFactory` with disk PNG cache.
pub struct ThumbEngine {
    tx: Sender<ThumbJob>,
    cache_dir: Arc<PathBuf>,
}

impl Default for ThumbEngine {
    fn default() -> Self {
        Self::spawn_default()
    }
}

fn default_cache_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("luna")
        .join("thumbs")
}

/// Computes deterministic FNV-1a 64-bit cache filename key for thumbnail disk cache.
pub(crate) fn thumb_cache_key(
    path: &str,
    modified: i64,
    file_size: u64,
    thumb_size: u32,
) -> String {
    let normalized = strip_extended_prefix(path).to_ascii_lowercase();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in normalized.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    for byte in modified.to_le_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    for byte in file_size.to_le_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    for byte in thumb_size.to_le_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}_{thumb_size}")
}

fn extract_thumbnail_sta(job: &ThumbJob) -> Option<String> {
    let wide = to_wide_z(&job.path);
    // SAFETY: `wide` is NUL-terminated UTF-16 path.
    let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    if attrs == INVALID_FILE_ATTRIBUTES {
        return None;
    }
    let cloud_only =
        (attrs & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS_U32 | FILE_ATTRIBUTE_OFFLINE.0)) != 0;
    let flags = if cloud_only {
        SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY
    } else {
        SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK
    };
    // SAFETY: Calling `SHCreateItemFromParsingName` on an initialized STA thread.
    let raw_factory = unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) };
    let factory: IShellItemImageFactory = raw_factory.ok()?;
    let side = job.thumb_size as i32;
    // SAFETY: Requests shell thumbnail bitmap; `OwnedBitmapGuard` destroys it on drop.
    let hbm = unsafe { factory.GetImage(SIZE { cx: side, cy: side }, flags) }.ok()?;
    let guard = OwnedBitmapGuard(hbm);
    let png = hbitmap_to_png_bytes(guard.0, 512)?;
    if let Some(parent) = job.cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = job.cache_path.with_extension("tmp");
    if fs::write(&tmp, &png).is_ok() {
        let _ = fs::rename(&tmp, &job.cache_path);
    }
    Some(encode_png_data_url(&png))
}

fn worker_loop(rx: Receiver<ThumbJob>) {
    let _com = ComGuard::enter();
    while let Ok(job) = rx.recv() {
        let res = extract_thumbnail_sta(&job);
        let _ = job.reply.send(Ok(res));
    }
}

impl ThumbEngine {
    /// Spawns a thumbnail engine using `%LOCALAPPDATA%\luna\thumbs` and 4 STA workers.
    pub fn spawn_default() -> Self {
        Self::with_cache_dir(default_cache_dir(), DEFAULT_WORKERS)
    }

    /// Spawns a thumbnail engine using a custom disk `cache_dir` and `workers` count.
    pub fn with_cache_dir(cache_dir: PathBuf, workers: usize) -> Self {
        let (tx, rx) = unbounded::<ThumbJob>();
        for idx in 0..workers.max(1) {
            let rx_clone = rx.clone();
            let _ = thread::Builder::new()
                .name(format!("luna-thumb-{idx}"))
                .spawn(move || worker_loop(rx_clone));
        }
        Self {
            tx,
            cache_dir: Arc::new(cache_dir),
        }
    }

    /// Returns a PNG data URL thumbnail (from disk cache or STA `IShellItemImageFactory`), or `None`.
    pub async fn get_thumbnail(
        &self,
        path: String,
        thumb_size: u32,
        modified: i64,
        file_size: u64,
    ) -> Result<Option<String>, AppError> {
        let clean_path = strip_extended_prefix(&path);
        if clean_path.trim().is_empty() || clean_path.contains('\0') {
            return Err(AppError::InvalidPath(path));
        }
        let clamped_size = thumb_size.clamp(64, 256);
        let key = thumb_cache_key(&clean_path, modified, file_size, clamped_size);
        let cache_path = self.cache_dir.join(format!("{key}.png"));
        let check_path = cache_path.clone();

        let cached = tokio::task::spawn_blocking(move || fs::read(&check_path).ok())
            .await
            .map_err(|e| AppError::Internal(e.to_string()))?;
        if let Some(bytes) = cached.filter(|b| !b.is_empty()) {
            return Ok(Some(encode_png_data_url(&bytes)));
        }

        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ThumbJob {
                path: clean_path,
                thumb_size: clamped_size,
                cache_path,
                reply,
            })
            .map_err(|_| AppError::Internal("Thumbnail worker pool stopped".into()))?;

        match tokio::time::timeout(Duration::from_secs(5), rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(AppError::Internal("Thumbnail job dropped".into())),
            Err(_) => Err(AppError::Timeout("get_thumbnail".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{thumb_cache_key, ThumbEngine};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn thumb_cache_key_is_deterministic_and_sensitive_to_inputs() {
        let a = thumb_cache_key(r"C:\Pics\Photo.PNG", 1000, 2048, 96);
        let b = thumb_cache_key(r"\\?\c:\pics\photo.png", 1000, 2048, 96);
        let c = thumb_cache_key(r"C:\Pics\Photo.PNG", 1001, 2048, 96);
        let d = thumb_cache_key(r"C:\Pics\Photo.PNG", 1000, 2048, 192);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d);
    }

    #[test]
    fn get_thumbnail_serves_existing_disk_cache_without_com() {
        let dir = tempdir().expect("temp cache");
        let path = r"C:\NonExistent\cached.png";
        let key = thumb_cache_key(path, 555, 777, 96);
        let fake_png = [137u8, 80, 78, 71, 13, 10, 26, 10];
        fs::write(dir.path().join(format!("{key}.png")), fake_png).unwrap();

        let engine = ThumbEngine::with_cache_dir(dir.path().to_path_buf(), 1);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("rt");
        let got = rt
            .block_on(engine.get_thumbnail(path.to_owned(), 96, 555, 777))
            .expect("cached ok");
        let url = got.expect("cached some");
        assert!(url.starts_with("data:image/png;base64,"));
    }
}
