//! Directory enumeration with `FindFirstFileExW` (basic info, large fetch), streamed in batches
//! and cancellable between entries.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::path::{display, normalize_extended, to_wide_z};
use crate::CoreError;
use windows::core::{Error as WinError, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, HANDLE, WIN32_ERROR};
use windows::Win32::Storage::FileSystem::{
    FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
    FIND_FIRST_EX_LARGE_FETCH, WIN32_FIND_DATAW,
};

/// OneDrive / Cloud Files status derived from `dwFileAttributes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudState {
    None,
    /// Online-only placeholder (`UNPINNED` / `RECALL_ON_DATA_ACCESS` / `RECALL_ON_OPEN` / `OFFLINE`).
    CloudOnly,
    /// Explicitly kept offline on this device (`FILE_ATTRIBUTE_PINNED`).
    AlwaysPinned,
}

const ATTR_OFFLINE: u32 = 0x0000_1000;
const ATTR_RECALL_ON_OPEN: u32 = 0x0004_0000;
const ATTR_PINNED: u32 = 0x0008_0000;
const ATTR_UNPINNED: u32 = 0x0010_0000;
const ATTR_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

/// Shared lowercase extension string interner so listings don't allocate per file.
#[derive(Clone, Debug)]
pub struct ExtInterner {
    map: HashMap<String, Arc<str>>,
    empty: Arc<str>,
}

impl Default for ExtInterner {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtInterner {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
            empty: Arc::from(""),
        }
    }

    pub fn empty(&self) -> Arc<str> {
        Arc::clone(&self.empty)
    }

    pub fn intern(&mut self, name: &str, is_dir: bool) -> Arc<str> {
        if is_dir {
            return Arc::clone(&self.empty);
        }
        let Some((stem, ext)) = name.rsplit_once('.') else {
            return Arc::clone(&self.empty);
        };
        if stem.is_empty() || ext.is_empty() {
            return Arc::clone(&self.empty);
        }
        let low = ext.to_ascii_lowercase();
        if let Some(a) = self.map.get(&low) {
            return Arc::clone(a);
        }
        let arc: Arc<str> = Arc::from(low.as_str());
        self.map.insert(low, Arc::clone(&arc));
        arc
    }
}

pub fn intern_ext_once(name: &str, is_dir: bool) -> Arc<str> {
    if is_dir {
        return Arc::from("");
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => {
            Arc::from(ext.to_ascii_lowercase().as_str())
        }
        _ => Arc::from(""),
    }
}

/// One directory entry. `modified` is a raw FILETIME (100 ns ticks since 1601).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: u64,
    /// Creation time, raw FILETIME like `modified`.
    pub created: u64,
    pub attrs: u32,
    /// Shared lowercase extension (`""` for directories or files without extension).
    pub ext: Arc<str>,
    /// Shared parent directory path when entries come from multiple folders (search); `None` when sharing the model's dir.
    pub parent: Option<Arc<str>>,
    /// Off-UI precomputed rank packing folder, tag priority, and cloud sync status.
    pub sort_rank: u32,
}

impl Default for FileEntry {
    fn default() -> Self {
        Self {
            name: String::new(),
            is_dir: false,
            size: 0,
            modified: 0,
            created: 0,
            attrs: 0,
            ext: Arc::from(""),
            parent: None,
            sort_rank: 0,
        }
    }
}

impl FileEntry {
    pub fn new(
        name: String,
        is_dir: bool,
        size: u64,
        modified: u64,
        created: u64,
        attrs: u32,
    ) -> Self {
        let ext = intern_ext_once(&name, is_dir);
        Self {
            name,
            is_dir,
            size,
            modified,
            created,
            attrs,
            ext,
            parent: None,
            sort_rank: 0,
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.attrs & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0
    }

    pub fn cloud_state(&self) -> CloudState {
        if self.attrs
            & (ATTR_UNPINNED | ATTR_RECALL_ON_DATA_ACCESS | ATTR_RECALL_ON_OPEN | ATTR_OFFLINE)
            != 0
        {
            CloudState::CloudOnly
        } else if self.attrs & ATTR_PINNED != 0 {
            CloudState::AlwaysPinned
        } else {
            CloudState::None
        }
    }

    /// Lowercase extension without the dot (`""` for folders), shared via `Arc<str>`.
    pub fn ext(&self) -> &str {
        &self.ext
    }

    /// Resolves full path using `parent` when set, otherwise joins `dir` and `self.name`.
    pub fn full_path(&self, dir: &str) -> String {
        if let Some(p) = &self.parent {
            return crate::path::join(p, &self.name);
        }
        if self.name.contains(":\\") || self.name.starts_with(r"\\") {
            self.name.clone()
        } else {
            crate::path::join(dir, &self.name)
        }
    }
}

/// Shared cancellation flag; cloning shares the same flag.
#[derive(Clone, Default, Debug)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

struct FindHandle(HANDLE);

impl Drop for FindHandle {
    fn drop(&mut self) {
        // SAFETY: Handle came from FindFirstFileExW and is closed exactly once here.
        let _ = unsafe { FindClose(self.0) };
    }
}

/// Enumerates `path`, calling `on_batch(entries, done)` every `batch` entries and once at the end.
/// Returns early without the final call when cancelled.
pub fn stream_dir<F>(
    path: &str,
    batch: usize,
    cancel: &CancelToken,
    mut on_batch: F,
) -> Result<(), CoreError>
where
    F: FnMut(Vec<FileEntry>, bool),
{
    let extended = normalize_extended(path)?;
    let shown = display(&extended);
    let batch = batch.max(1);
    let mut data = WIN32_FIND_DATAW::default();
    let Some(handle) = open(&extended, &shown, &mut data)? else {
        on_batch(Vec::new(), true);
        return Ok(());
    };
    let mut buf = Vec::with_capacity(batch);
    let mut interner = ExtInterner::new();
    loop {
        if cancel.is_cancelled() {
            return Ok(());
        }
        if let Some(entry) = entry_from(&data, &mut interner) {
            buf.push(entry);
            if buf.len() >= batch {
                on_batch(
                    std::mem::replace(&mut buf, Vec::with_capacity(batch)),
                    false,
                );
            }
        }
        // SAFETY: Open find handle and valid out buffer.
        if let Err(err) = unsafe { FindNextFileW(handle.0, &raw mut data) } {
            let code = win32_code(&err);
            if code == ERROR_NO_MORE_FILES.0 {
                break;
            }
            return Err(CoreError::from_win32(code, &shown));
        }
    }
    if !cancel.is_cancelled() {
        on_batch(buf, true);
    }
    Ok(())
}

fn open(
    extended: &str,
    shown: &str,
    data: &mut WIN32_FIND_DATAW,
) -> Result<Option<FindHandle>, CoreError> {
    let pattern = to_wide_z(&if extended.ends_with('\\') {
        format!("{extended}*")
    } else {
        format!("{extended}\\*")
    });
    // SAFETY: `pattern` is NUL-terminated UTF-16; `data` is valid writable memory.
    let res = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&raw mut *data).cast::<c_void>(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    match res {
        Ok(h) => Ok(Some(FindHandle(h))),
        // An existing but empty directory (e.g. a drive root with nothing) reports FILE_NOT_FOUND.
        Err(e)
            if win32_code(&e) == ERROR_FILE_NOT_FOUND.0 && std::path::Path::new(shown).is_dir() =>
        {
            Ok(None)
        }
        Err(e) => Err(CoreError::from_win32(win32_code(&e), shown)),
    }
}

fn win32_code(err: &WinError) -> u32 {
    WIN32_ERROR::from_error(err).map_or(err.code().0 as u32, |w| w.0)
}

fn entry_from(data: &WIN32_FIND_DATAW, interner: &mut ExtInterner) -> Option<FileEntry> {
    let len = data
        .cFileName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(data.cFileName.len());
    let name = String::from_utf16_lossy(&data.cFileName[..len]);
    if name == "." || name == ".." {
        return None;
    }
    let is_dir = data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    let size = if is_dir {
        0
    } else {
        (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow)
    };
    let modified = (u64::from(data.ftLastWriteTime.dwHighDateTime) << 32)
        | u64::from(data.ftLastWriteTime.dwLowDateTime);
    let ext = interner.intern(&name, is_dir);
    Some(FileEntry {
        name,
        is_dir,
        size,
        modified,
        created: (u64::from(data.ftCreationTime.dwHighDateTime) << 32)
            | u64::from(data.ftCreationTime.dwLowDateTime),
        attrs: data.dwFileAttributes,
        ext,
        parent: None,
        sort_rank: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::{stream_dir, CancelToken, FileEntry};
    use crate::CoreError;
    use std::fs;

    fn collect(path: &str, batch: usize) -> Result<(Vec<FileEntry>, usize), CoreError> {
        let mut all = Vec::new();
        let mut calls = 0;
        stream_dir(path, batch, &CancelToken::default(), |b, _| {
            calls += 1;
            all.extend(b);
        })?;
        Ok((all, calls))
    }

    #[test]
    fn lists_files_folders_and_unicode_in_batches() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("thư mục")).unwrap();
        for i in 0..5 {
            fs::write(dir.path().join(format!("f{i}.txt")), b"abc").unwrap();
        }
        let (entries, calls) = collect(dir.path().to_str().unwrap(), 2).unwrap();
        assert_eq!(entries.len(), 6);
        assert_eq!(calls, 4);
        let folder = entries.iter().find(|e| e.name == "thư mục").unwrap();
        assert!(folder.is_dir);
        let file = entries.iter().find(|e| e.name == "f0.txt").unwrap();
        assert_eq!((file.size, file.ext()), (3, "txt"));
        assert!(file.modified > 0);
    }

    #[test]
    fn empty_dir_and_errors() {
        let dir = tempfile::tempdir().unwrap();
        let (entries, calls) = collect(dir.path().to_str().unwrap(), 10).unwrap();
        assert!(entries.is_empty());
        assert_eq!(calls, 1);
        let missing = dir.path().join("nope");
        assert!(matches!(
            collect(missing.to_str().unwrap(), 10),
            Err(CoreError::NotFound(_))
        ));
    }

    #[test]
    fn cancelled_listing_emits_nothing_final() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a"), b"").unwrap();
        let token = CancelToken::default();
        token.cancel();
        let mut called = false;
        stream_dir(dir.path().to_str().unwrap(), 10, &token, |_, _| {
            called = true
        })
        .unwrap();
        assert!(!called);
    }

    #[test]
    fn extension_rules() {
        let e = |name: &str, is_dir| FileEntry::new(name.into(), is_dir, 0, 0, 0, 0);
        assert_eq!(e("A.TXT", false).ext(), "txt");
        assert_eq!(e(".gitignore", false).ext(), "");
        assert_eq!(e("folder.d", true).ext(), "");
        let mut int = super::ExtInterner::new();
        let a = int.intern("foo.DLL", false);
        let b = int.intern("bar.dll", false);
        assert!(std::sync::Arc::ptr_eq(&a, &b));
    }
}
