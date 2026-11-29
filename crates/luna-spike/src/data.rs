//! Deterministic fake rows so the spike needs no file system access.

pub const ROW_COUNT: usize = 100_000;

const KINDS: [(&str, &str, (u8, u8, u8)); 6] = [
    ("txt", "Text Document", (138, 160, 190)),
    ("png", "PNG Image", (94, 186, 125)),
    ("pdf", "PDF Document", (220, 92, 92)),
    ("rs", "Rust Source", (222, 140, 70)),
    ("zip", "ZIP Archive", (176, 132, 220)),
    ("", "File folder", (232, 190, 84)),
];

pub struct Row {
    pub name: String,
    pub kind: &'static str,
    pub date: String,
    pub size: String,
    pub icon: (u8, u8, u8),
    pub is_folder: bool,
}

/// Builds row `i`. Cheap enough to call per visible row per frame.
pub fn row(i: usize) -> Row {
    let (ext, kind, icon) = KINDS[(i * 7 + i / 13) % KINDS.len()];
    let is_folder = ext.is_empty();
    let name = if is_folder {
        format!("Project folder {i:06}")
    } else {
        format!("luna_sample_file_{i:06}.{ext}")
    };
    let day = 1 + (i * 31) % 28;
    let month = 1 + (i / 28) % 12;
    let date = format!(
        "2026-{month:02}-{day:02} {:02}:{:02}",
        (i * 7) % 24,
        (i * 13) % 60
    );
    let size = if is_folder {
        String::new()
    } else {
        format_size(((i as u64).wrapping_mul(2_654_435_761) % 5_000_000_000) + 120)
    };
    Row {
        name,
        kind,
        date,
        size,
        icon,
        is_folder,
    }
}

/// Human-readable size with binary units, like Explorer.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::{format_size, row, ROW_COUNT};

    #[test]
    fn rows_are_deterministic_and_folders_have_no_size() {
        let a = row(1234);
        let b = row(1234);
        assert_eq!(a.name, b.name);
        assert_eq!(a.date, b.date);
        for i in 0..200 {
            let r = row(i);
            assert_eq!(r.is_folder, r.size.is_empty());
        }
        assert!(row(ROW_COUNT - 1).name.contains("099999"));
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 MB");
    }
}
