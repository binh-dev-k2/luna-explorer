use crate::error::AppError;
use crate::model::QuickAccessItem;
use std::path::Path;
use windows::core::{GUID, PWSTR};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

struct CoTaskMemStr(PWSTR);

impl Drop for CoTaskMemStr {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            // SAFETY: Pointer was allocated by `SHGetKnownFolderPath` via `CoTaskMemAlloc`.
            unsafe { CoTaskMemFree(Some(self.0 .0.cast())) };
        }
    }
}

fn resolve_known_folder(folder_id: &GUID) -> Option<String> {
    // SAFETY: `folder_id` points to a valid static `KNOWNFOLDERID`.
    let raw = unsafe { SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None) }.ok()?;
    let guard = CoTaskMemStr(raw);
    // SAFETY: `guard.0` is a valid NUL-terminated UTF-16 string until `guard` drops.
    let path = unsafe { guard.0.to_string() }.ok()?;
    (!path.is_empty() && Path::new(&path).is_dir()).then_some(path)
}

/// Synchronously resolves existing Windows Known Folders for the Quick Access sidebar.
pub fn list_quick_access_sync() -> Vec<QuickAccessItem> {
    let entries: [(&str, &GUID); 6] = [
        ("desktop", &FOLDERID_Desktop),
        ("downloads", &FOLDERID_Downloads),
        ("documents", &FOLDERID_Documents),
        ("pictures", &FOLDERID_Pictures),
        ("music", &FOLDERID_Music),
        ("videos", &FOLDERID_Videos),
    ];

    let mut items = Vec::with_capacity(entries.len());
    for (kind, guid) in entries {
        if let Some(path) = resolve_known_folder(guid) {
            let name = Path::new(&path)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(kind)
                .to_owned();
            items.push(QuickAccessItem {
                id: kind.to_owned(),
                name,
                path,
                kind: kind.to_owned(),
            });
        }
    }
    items
}

/// Returns standard Windows Known Folders (Desktop, Downloads, Documents, Pictures, Music, Videos).
pub async fn list_quick_access() -> Result<Vec<QuickAccessItem>, AppError> {
    tokio::task::spawn_blocking(list_quick_access_sync)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))
}
