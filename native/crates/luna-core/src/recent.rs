//! Recently used files and folders, as Windows records them: shortcuts in the user's
//! `Recent` folder. Targets are read with `SLGP_RAWPATH`, which uses the data stored inside the
//! shortcut and never touches the target (so a dead network path cannot block).
//!
//! [`recent_items`] needs a COM-initialized thread; call it off the UI thread.

use std::ffi::c_void;

use crate::path::to_wide_z;
use windows::core::{Interface, GUID, PCWSTR};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, WIN32_FIND_DATAW};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Recent, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT, SLGP_RAWPATH,
};

#[derive(Clone, Debug, PartialEq)]
pub struct RecentItem {
    /// Display name (target file name).
    pub name: String,
    /// Full target path.
    pub target: String,
    pub is_dir: bool,
    /// When it was last used (shortcut write time, raw FILETIME).
    pub used: u64,
}

fn recent_dir() -> Option<String> {
    let id: GUID = FOLDERID_Recent;
    // SAFETY: Valid KNOWNFOLDERID; the shell allocation is freed below.
    let raw = unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: NUL-terminated shell string.
    let path = unsafe { raw.to_string() }.ok();
    // SAFETY: Free exactly once.
    unsafe { CoTaskMemFree(Some(raw.0 as *const c_void)) };
    path
}

fn filetime_of(meta: &std::fs::Metadata) -> u64 {
    use std::os::windows::fs::MetadataExt;
    meta.last_write_time()
}

/// Reads one shortcut's raw target. Returns `None` for shortcuts without a file system target.
pub fn read_shortcut(link: &IShellLinkW, lnk_path: &str) -> Option<(String, bool)> {
    let wide = to_wide_z(lnk_path);
    let persist: IPersistFile = link.cast().ok()?;
    // SAFETY: Loads the .lnk file read-only into our link object.
    unsafe { persist.Load(PCWSTR(wide.as_ptr()), STGM_READ) }.ok()?;
    let mut buf = [0u16; 1024];
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: Buffers are local; RAWPATH avoids resolving or touching the target.
    unsafe { link.GetPath(&mut buf, &raw mut data, SLGP_RAWPATH.0 as u32) }.ok()?;
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if len == 0 {
        return None;
    }
    let target = String::from_utf16_lossy(&buf[..len]);
    Some((
        target,
        data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0,
    ))
}

/// Up to `limit` most recently used items, newest first.
pub fn recent_items(limit: usize) -> Vec<RecentItem> {
    let Some(dir) = recent_dir() else {
        return Vec::new();
    };
    let Ok(read) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut links: Vec<(u64, String)> = read
        .filter_map(Result::ok)
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
        })
        .filter_map(|e| {
            Some((
                filetime_of(&e.metadata().ok()?),
                e.path().to_string_lossy().into_owned(),
            ))
        })
        .collect();
    links.sort_by(|a, b| b.0.cmp(&a.0));
    // SAFETY: In-proc shell link object on a COM-initialized thread.
    let Ok(link) =
        (unsafe { CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) })
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (used, lnk) in links {
        if out.len() >= limit {
            break;
        }
        let Some((target, is_dir)) = read_shortcut(&link, &lnk) else {
            continue;
        };
        let name = target
            .trim_end_matches('\\')
            .rsplit('\\')
            .next()
            .unwrap_or(&target)
            .to_owned();
        if name.is_empty()
            || out
                .iter()
                .any(|i: &RecentItem| i.target.eq_ignore_ascii_case(&target))
        {
            continue;
        }
        out.push(RecentItem {
            name,
            target,
            is_dir,
            used,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::recent_items;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    #[test]
    fn reads_recent_items_without_duplicates() {
        // SAFETY: Test thread initializes its own STA.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let items = recent_items(10);
        assert!(items.len() <= 10);
        for w in items.windows(2) {
            assert!(w[0].used >= w[1].used, "newest first");
            assert!(!w[0].target.eq_ignore_ascii_case(&w[1].target));
        }
        assert!(items.iter().all(|i| !i.name.is_empty()));
    }
}
