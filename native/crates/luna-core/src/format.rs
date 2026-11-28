//! Human-readable sizes, dates and type labels.

use crate::FileEntry;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

/// Binary-unit size like Explorer ("1.5 KB"); empty for folders.
pub fn size(entry: &FileEntry) -> String {
    if entry.is_dir {
        return String::new();
    }
    bytes(entry.size)
}

pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[unit])
    }
}

/// Local "YYYY-MM-DD HH:MM" for a raw FILETIME; empty when unknown.
pub fn filetime(raw: u64) -> String {
    if raw == 0 {
        return String::new();
    }
    let ft = FILETIME {
        dwLowDateTime: raw as u32,
        dwHighDateTime: (raw >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: All pointers reference locals; a null time zone selects the current one.
    let ok = unsafe {
        FileTimeToSystemTime(&raw const ft, &raw mut utc).is_ok()
            && SystemTimeToTzSpecificLocalTime(None, &raw const utc, &raw mut local).is_ok()
    };
    if !ok {
        return String::new();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute
    )
}

/// Short type label (shell type names come later via the preview/shell helper).
pub fn type_label(entry: &FileEntry) -> String {
    if entry.is_dir {
        return "File folder".to_owned();
    }
    let ext = entry.ext();
    if ext.is_empty() {
        "File".to_owned()
    } else {
        format!("{} File", ext.to_ascii_uppercase())
    }
}

#[cfg(test)]
mod tests {
    use super::{bytes, filetime, size, type_label};
    use crate::FileEntry;

    #[test]
    fn sizes_and_types() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1536), "1.5 KB");
        let f = FileEntry {
            name: "a.Png".into(),
            is_dir: false,
            size: 2048,
            modified: 0,
            attrs: 0,
        };
        assert_eq!(
            (size(&f).as_str(), type_label(&f).as_str()),
            ("2.0 KB", "PNG File")
        );
        let d = FileEntry { is_dir: true, ..f };
        assert_eq!(
            (size(&d).as_str(), type_label(&d).as_str()),
            ("", "File folder")
        );
    }

    #[test]
    fn filetime_formatting() {
        assert_eq!(filetime(0), "");
        // 2024-01-01 00:00 UTC; local time may shift the date by at most one day.
        let s = filetime(133_485_408_000_000_000);
        assert_eq!(s.len(), 16);
        assert!(s.starts_with("2023-12-31") || s.starts_with("2024-01-01"));
    }
}
