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

/// Explorer-like relative time: "Just now", "12 min ago", "3 h ago", "Yesterday", else a date.
pub fn relative(raw: u64, now: u64) -> String {
    const TICKS_PER_MIN: u64 = 600_000_000;
    if raw == 0 {
        return String::new();
    }
    let mins = now.saturating_sub(raw) / TICKS_PER_MIN;
    match mins {
        0 => "Just now".to_owned(),
        1..=59 => format!("{mins} min ago"),
        60..=1439 => format!("{} h ago", mins / 60),
        1440..=2879 => "Yesterday".to_owned(),
        _ => filetime(raw).get(..10).unwrap_or_default().to_owned(),
    }
}

/// Current time as a raw FILETIME.
pub fn now_filetime() -> u64 {
    // SAFETY: Fills a local FILETIME.
    let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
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
            created: 0,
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
    fn relative_times() {
        use super::relative;
        let now = 133_485_408_000_000_000u64;
        let min = 600_000_000u64;
        assert_eq!(relative(now - 10, now), "Just now");
        assert_eq!(relative(now - 5 * min, now), "5 min ago");
        assert_eq!(relative(now - 180 * min, now), "3 h ago");
        assert_eq!(relative(now - 1500 * min, now), "Yesterday");
        assert_eq!(relative(now - 10_000 * min, now).len(), 10);
        assert_eq!(relative(0, now), "");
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
