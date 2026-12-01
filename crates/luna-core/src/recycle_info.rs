//! Parsing Windows Recycle Bin `$I` metadata files and filename-extension fallback helpers.

use std::path::Path;

use crate::path::join;

/// Metadata decoded from a `$Ixxxx.ext` Recycle Bin index file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InfoRecord {
    pub size: u64,
    pub deleted: u64,
    pub original_path: String,
}

/// Maps a Recycle Bin data path (`...\$Rxxxx.ext`) to its index path (`...\$Ixxxx.ext`).
pub(crate) fn bin_info_file(bin: &str) -> Option<String> {
    let (dir, name) = bin.rsplit_once('\\')?;
    let rest = name
        .strip_prefix("$R")
        .or_else(|| name.strip_prefix("$r"))?;
    Some(format!("{dir}\\$I{rest}"))
}

/// Decodes a Recycle Bin `$I` v1 or v2 binary buffer, validating all lengths and bounds.
pub(crate) fn parse_info(data: &[u8]) -> Option<InfoRecord> {
    const HEADER_V1_LEN: usize = 24;
    const V1_CHARS: usize = 260;
    const HEADER_V2_LEN: usize = 28;
    const MAX_V2_CHARS: usize = 32_768;

    if data.len() < HEADER_V1_LEN {
        return None;
    }
    let version = u64::from_le_bytes(data[0..8].try_into().ok()?);
    let size = u64::from_le_bytes(data[8..16].try_into().ok()?);
    let deleted = u64::from_le_bytes(data[16..24].try_into().ok()?);

    let utf16_bytes = match version {
        1 => {
            let end = HEADER_V1_LEN + V1_CHARS * 2;
            if data.len() < end {
                return None;
            }
            &data[HEADER_V1_LEN..end]
        }
        2 => {
            if data.len() < HEADER_V2_LEN {
                return None;
            }
            let chars = u32::from_le_bytes(data[24..28].try_into().ok()?) as usize;
            if chars == 0 || chars > MAX_V2_CHARS {
                return None;
            }
            let byte_len = chars.checked_mul(2)?;
            let end = HEADER_V2_LEN.checked_add(byte_len)?;
            if end > data.len() {
                return None;
            }
            &data[HEADER_V2_LEN..end]
        }
        _ => return None,
    };

    let units: Vec<u16> = utf16_bytes
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .take_while(|&c| c != 0)
        .collect();
    if units.is_empty() {
        return None;
    }
    let original_path = String::from_utf16(&units).ok()?;
    Some(InfoRecord {
        size,
        deleted,
        original_path,
    })
}

/// Reads and parses the sibling `$I` file for a `$R` Recycle Bin parsing name.
pub(crate) fn read_info_for(parsing_name: &str) -> Option<InfoRecord> {
    const MAX_INFO_FILE_BYTES: u64 = 131_072;
    let info_path = bin_info_file(parsing_name)?;
    let meta = std::fs::metadata(Path::new(&info_path)).ok()?;
    if meta.len() > MAX_INFO_FILE_BYTES {
        return None;
    }
    let bytes = std::fs::read(info_path).ok()?;
    parse_info(&bytes)
}

/// Splits an original path into `(original_dir, file_name)`, keeping `X:\` for drive roots.
pub(crate) fn split_original_path(original_path: &str) -> Option<(String, String)> {
    let trimmed = original_path.trim_end_matches('\\');
    let (dir, name) = trimmed.rsplit_once('\\')?;
    if dir.is_empty() || name.is_empty() {
        return None;
    }
    let original_dir = if dir.len() == 2 && dir.as_bytes()[1] == b':' {
        format!("{dir}\\")
    } else {
        dir.to_owned()
    };
    Some((original_dir, name.to_owned()))
}

/// Fallback helper: if Windows hid the extension in `shell_name`, re-attaches it from `$Rxxxx.ext`.
pub(crate) fn ensure_extension(shell_name: &str, parsing_name: &str, is_dir: bool) -> String {
    if is_dir {
        return shell_name.to_owned();
    }
    let bin_name = parsing_name.rsplit('\\').next().unwrap_or(parsing_name);
    let Some(dot) = bin_name.rfind('.') else {
        return shell_name.to_owned();
    };
    let ext = &bin_name[dot..];
    if dot == 0 || ext.len() <= 1 {
        return shell_name.to_owned();
    }
    if shell_name.to_lowercase().ends_with(&ext.to_lowercase()) {
        shell_name.to_owned()
    } else {
        format!("{shell_name}{ext}")
    }
}

/// Resolves `(name, original_dir, original_path, deleted, size)` preferring the sibling `$I` file.
pub(crate) fn resolve_fields(
    parsing_name: &str,
    is_dir: bool,
    shell_dir: String,
    shell_deleted: u64,
    shell_size: u64,
    fallback_name: impl FnOnce() -> Option<String>,
) -> (String, String, String, u64, u64) {
    let info_rec = read_info_for(parsing_name);
    let from_info = info_rec
        .as_ref()
        .and_then(|r| split_original_path(&r.original_path).map(|split| (r, split)));
    let (name, original_dir, original_path, deleted, raw_size) = match from_info {
        Some((rec, (dir, name))) => (
            name.clone(),
            dir.clone(),
            join(&dir, &name),
            if rec.deleted > 0 {
                rec.deleted
            } else {
                shell_deleted
            },
            if shell_size > 0 { shell_size } else { rec.size },
        ),
        None => {
            let raw_name = fallback_name().unwrap_or_else(|| parsing_name.to_owned());
            let name = ensure_extension(&raw_name, parsing_name, is_dir);
            let original_path = if shell_dir.is_empty() {
                String::new()
            } else {
                join(&shell_dir, &name)
            };
            (name, shell_dir, original_path, shell_deleted, shell_size)
        }
    };
    let size = if is_dir {
        0
    } else if raw_size > 0 {
        raw_size
    } else {
        std::fs::metadata(parsing_name).map_or(0, |m| m.len())
    };
    (name, original_dir, original_path, deleted, size)
}

#[cfg(test)]
mod tests {
    use super::{bin_info_file, ensure_extension, parse_info, split_original_path, InfoRecord};

    fn make_v2(size: u64, deleted: u64, path: &str) -> Vec<u8> {
        let mut units: Vec<u16> = path.encode_utf16().collect();
        units.push(0);
        let mut out = Vec::with_capacity(28 + units.len() * 2);
        out.extend_from_slice(&2u64.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&deleted.to_le_bytes());
        out.extend_from_slice(&(units.len() as u32).to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out
    }

    fn make_v1(size: u64, deleted: u64, path: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(24 + 260 * 2);
        out.extend_from_slice(&1u64.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&deleted.to_le_bytes());
        let mut fixed = [0u16; 260];
        for (slot, u) in fixed.iter_mut().zip(path.encode_utf16()) {
            *slot = u;
        }
        for u in fixed {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out
    }

    #[test]
    fn parses_v2_and_splits_paths() {
        let buf = make_v2(42, 133_500_000_000_000_000, r"D:\Tài liệu\report.txt");
        assert_eq!(
            parse_info(&buf),
            Some(InfoRecord {
                size: 42,
                deleted: 133_500_000_000_000_000,
                original_path: r"D:\Tài liệu\report.txt".into(),
            })
        );
        assert_eq!(
            split_original_path(r"D:\Tài liệu\report.txt"),
            Some((r"D:\Tài liệu".into(), "report.txt".into()))
        );
        assert_eq!(
            split_original_path(r"C:\root.txt"),
            Some((r"C:\".into(), "root.txt".into()))
        );
        assert_eq!(split_original_path(r"\bad"), None);
    }

    #[test]
    fn parses_v1_fixed_260_utf16_path() {
        let buf = make_v1(1024, 999, r"C:\Users\tên\a.txt");
        assert_eq!(buf.len(), 544);
        assert_eq!(
            parse_info(&buf),
            Some(InfoRecord {
                size: 1024,
                deleted: 999,
                original_path: r"C:\Users\tên\a.txt".into(),
            })
        );
    }

    #[test]
    fn rejects_corrupt_and_truncated_info_files() {
        assert_eq!(parse_info(&[]), None);
        assert_eq!(parse_info(&[0u8; 23]), None);

        // Unknown versions (0 and 3).
        let mut bad_ver = make_v2(1, 2, r"C:\a.txt");
        bad_ver[0..8].copy_from_slice(&0u64.to_le_bytes());
        assert_eq!(parse_info(&bad_ver), None);
        bad_ver[0..8].copy_from_slice(&3u64.to_le_bytes());
        assert_eq!(parse_info(&bad_ver), None);

        // Truncated v1 (< 544 bytes).
        let v1 = make_v1(1, 2, r"C:\a.txt");
        assert_eq!(parse_info(&v1[..543]), None);

        // Truncated v2 header, zero char count, oversized char count, truncated string.
        let v2 = make_v2(1, 2, r"C:\a.txt");
        assert_eq!(parse_info(&v2[..27]), None);
        assert_eq!(parse_info(&v2[..v2.len() - 1]), None);

        let mut zero_len = v2.clone();
        zero_len[24..28].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(parse_info(&zero_len), None);

        let mut huge_len = v2.clone();
        huge_len[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parse_info(&huge_len), None);

        // Empty (NUL-only) path.
        let empty_v1 = make_v1(1, 2, "");
        assert_eq!(parse_info(&empty_v1), None);

        // Unpaired UTF-16 surrogate in v2 path.
        let mut bad_utf16 = Vec::new();
        bad_utf16.extend_from_slice(&2u64.to_le_bytes());
        bad_utf16.extend_from_slice(&1u64.to_le_bytes());
        bad_utf16.extend_from_slice(&2u64.to_le_bytes());
        bad_utf16.extend_from_slice(&2u32.to_le_bytes());
        bad_utf16.extend_from_slice(&0xD800u16.to_le_bytes());
        bad_utf16.extend_from_slice(&0u16.to_le_bytes());
        assert_eq!(parse_info(&bad_utf16), None);
    }

    #[test]
    fn fallback_ensure_extension_preserves_file_ext_only() {
        assert_eq!(
            ensure_extension("report", r"D:\$RECYCLE.BIN\S-1\$RABC.txt", false),
            "report.txt"
        );
        assert_eq!(
            ensure_extension("report.TXT", r"D:\$RECYCLE.BIN\S-1\$RABC.txt", false),
            "report.TXT"
        );
        assert_eq!(
            ensure_extension("archive.tar", r"D:\$RECYCLE.BIN\S-1\$RABC.gz", false),
            "archive.tar.gz"
        );
        assert_eq!(
            ensure_extension("folder.v1", r"D:\$RECYCLE.BIN\S-1\$RABC.v1", true),
            "folder.v1"
        );
        assert_eq!(
            ensure_extension("README", r"D:\$RECYCLE.BIN\S-1\$RABC", false),
            "README"
        );
        assert_eq!(
            bin_info_file(r"D:\$Recycle.Bin\S-1\$rXYZ.txt").as_deref(),
            Some(r"D:\$Recycle.Bin\S-1\$IXYZ.txt")
        );
    }
}
