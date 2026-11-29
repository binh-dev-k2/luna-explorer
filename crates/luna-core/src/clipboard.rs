//! Explorer-compatible clipboard: files as `CF_HDROP` plus "Preferred DropEffect" (copy vs cut),
//! and plain Unicode text for "Copy as path".

use crate::path::to_wide_z;
use crate::CoreError;
use windows::core::w;
use windows::Win32::Foundation::GlobalFree;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};

const DROPEFFECT_COPY: u32 = 1;
const DROPEFFECT_MOVE: u32 = 2;

/// Serialized `DROPFILES` header followed by a double-NUL-terminated UTF-16 path list.
pub fn build_hdrop(paths: &[String]) -> Vec<u8> {
    let header = size_of::<DROPFILES>();
    let mut wide: Vec<u16> = Vec::new();
    for p in paths {
        wide.extend(p.encode_utf16());
        wide.push(0);
    }
    wide.push(0);
    let mut out = vec![0u8; header];
    out[0..4].copy_from_slice(&(header as u32).to_le_bytes());
    // `fWide` is the last 4-byte field of DROPFILES.
    out[header - 4..header].copy_from_slice(&1u32.to_le_bytes());
    out.extend(wide.iter().flat_map(|c| c.to_le_bytes()));
    out
}

/// Copies `bytes` into a movable global block (caller hands it to the clipboard or frees it).
fn global_from(bytes: &[u8]) -> Result<HGLOBAL, CoreError> {
    let err = |what: &str| CoreError::Win32 {
        code: 0,
        path: what.to_owned(),
    };
    // SAFETY: Allocate, lock, copy exactly `bytes.len()` bytes, unlock.
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|_| err("GlobalAlloc"))?;
        let ptr = GlobalLock(mem).cast::<u8>();
        if ptr.is_null() {
            let _ = GlobalFree(Some(mem));
            return Err(err("GlobalLock"));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(mem);
        Ok(mem)
    }
}

/// Puts `bytes` on the (already open) clipboard under `format`; frees the block on failure.
fn put(format: u32, bytes: &[u8]) -> Result<(), CoreError> {
    let mem = global_from(bytes)?;
    // SAFETY: On success the clipboard owns `mem`; on failure we free it.
    unsafe {
        if SetClipboardData(format, Some(HANDLE(mem.0))).is_err() {
            let _ = GlobalFree(Some(mem));
            return Err(CoreError::Win32 {
                code: 0,
                path: "SetClipboardData".into(),
            });
        }
    }
    Ok(())
}

fn with_clipboard<T>(
    owner: Option<HWND>,
    f: impl FnOnce() -> Result<T, CoreError>,
) -> Result<T, CoreError> {
    // SAFETY: Open/close bracket around clipboard access on this thread.
    unsafe { OpenClipboard(owner) }.map_err(|e| CoreError::Win32 {
        code: e.code().0 as u32,
        path: "clipboard".into(),
    })?;
    let result = f();
    // SAFETY: Matches the successful OpenClipboard.
    let _ = unsafe { CloseClipboard() };
    result
}

fn drop_effect_format() -> u32 {
    // SAFETY: Registering a well-known clipboard format name.
    unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) }
}

/// Places files on the clipboard for Explorer-compatible paste. `cut` marks them for moving.
pub fn set_files(owner: HWND, paths: &[String], cut: bool) -> Result<(), CoreError> {
    with_clipboard(Some(owner), || {
        // SAFETY: Clipboard is open and owned by `owner`.
        unsafe { EmptyClipboard() }.map_err(|_| CoreError::Win32 {
            code: 0,
            path: "EmptyClipboard".into(),
        })?;
        put(u32::from(CF_HDROP.0), &build_hdrop(paths))?;
        let effect = if cut {
            DROPEFFECT_MOVE
        } else {
            DROPEFFECT_COPY
        };
        put(drop_effect_format(), &effect.to_le_bytes())
    })
}

/// Places plain text on the clipboard.
pub fn set_text(owner: HWND, text: &str) -> Result<(), CoreError> {
    let wide = to_wide_z(text);
    let bytes: Vec<u8> = wide.iter().flat_map(|c| c.to_le_bytes()).collect();
    with_clipboard(Some(owner), || {
        // SAFETY: Clipboard is open and owned by `owner`.
        unsafe { EmptyClipboard() }.map_err(|_| CoreError::Win32 {
            code: 0,
            path: "EmptyClipboard".into(),
        })?;
        put(u32::from(CF_UNICODETEXT.0), &bytes)
    })
}

/// Plain text on the clipboard, if any.
pub fn get_text(owner: HWND) -> Option<String> {
    // SAFETY: Format availability check needs no open clipboard.
    unsafe { IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT.0)) }.ok()?;
    with_clipboard(Some(owner), || {
        // SAFETY: Clipboard is open; the block is locked only while we copy it out and is read
        // up to its NUL terminator (CF_UNICODETEXT is always NUL-terminated).
        let text = unsafe {
            GetClipboardData(u32::from(CF_UNICODETEXT.0))
                .ok()
                .and_then(|h| {
                    let mem = HGLOBAL(h.0);
                    let ptr = GlobalLock(mem).cast::<u16>();
                    if ptr.is_null() {
                        return None;
                    }
                    let len = (0..).take_while(|&i| *ptr.add(i) != 0).count();
                    let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                    let _ = GlobalUnlock(mem);
                    Some(s)
                })
        };
        Ok(text)
    })
    .ok()
    .flatten()
}

/// Paths of an `HDROP` block.
pub(crate) fn read_hdrop(hdrop: HDROP) -> Vec<String> {
    // SAFETY: Querying a valid HDROP; buffers are sized from the reported lengths.
    unsafe {
        let count = DragQueryFileW(hdrop, u32::MAX, None);
        (0..count)
            .filter_map(|i| {
                let len = DragQueryFileW(hdrop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                let got = DragQueryFileW(hdrop, i, Some(&mut buf)) as usize;
                (got > 0).then(|| String::from_utf16_lossy(&buf[..got]))
            })
            .collect()
    }
}

/// Files on the clipboard and whether they were cut, or `None` when there are none.
pub fn get_files(owner: HWND) -> Option<(Vec<String>, bool)> {
    // SAFETY: Format availability check needs no open clipboard.
    unsafe { IsClipboardFormatAvailable(u32::from(CF_HDROP.0)) }.ok()?;
    with_clipboard(Some(owner), || {
        // SAFETY: Clipboard is open; the handle stays valid until it closes.
        let files = unsafe { GetClipboardData(u32::from(CF_HDROP.0)) }
            .map(|h| read_hdrop(HDROP(h.0)))
            .unwrap_or_default();
        let cut = read_effect().is_some_and(|e| e & DROPEFFECT_MOVE != 0);
        Ok((files, cut))
    })
    .ok()
    .filter(|(f, _)| !f.is_empty())
}

fn read_effect() -> Option<u32> {
    // SAFETY: Clipboard is open (called inside `with_clipboard`); we only read 4 bytes.
    unsafe {
        let h = GetClipboardData(drop_effect_format()).ok()?;
        let mem = HGLOBAL(h.0);
        let ptr = GlobalLock(mem).cast::<u32>();
        if ptr.is_null() {
            return None;
        }
        let v = ptr.read_unaligned();
        let _ = GlobalUnlock(mem);
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::{build_hdrop, global_from, read_hdrop};
    use windows::Win32::Foundation::GlobalFree;
    use windows::Win32::UI::Shell::HDROP;

    #[test]
    fn hdrop_round_trips_unicode_paths() {
        let paths = vec![r"C:\Thư mục\a.txt".to_owned(), r"D:\b c\d".to_owned()];
        let bytes = build_hdrop(&paths);
        let mem = global_from(&bytes).unwrap();
        assert_eq!(read_hdrop(HDROP(mem.0)), paths);
        // SAFETY: Freeing the block we allocated (never given to the clipboard).
        let _ = unsafe { GlobalFree(Some(mem)) };
    }
}
