//! Read-only ZIP Central Directory parser, virtual directory listing, and Zip Slip / Bomb guards.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::{CoreError, FileEntry};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_DIRECTORY};
use windows::Win32::System::Time::SystemTimeToFileTime;

const EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];
const ZIP64_LOC_SIG: [u8; 4] = [0x50, 0x4B, 0x06, 0x07];
const ZIP64_EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x06, 0x06];
const CD_SIG: [u8; 4] = [0x50, 0x4B, 0x01, 0x02];
const MAX_ZIP_ENTRIES: usize = 50_000;
const MAX_EXTRACT_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_BOMB_RATIO: u64 = 100;
const RATIO_THRESHOLD_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipRecord {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub compressed: u64,
    pub modified: u64,
}

/// Splits `"D:\a\b.zip\sub\dir"` into `("D:\\a\\b.zip", "sub/dir")` if the `.zip` exists on disk.
pub fn split_zip_path(raw: &str) -> Option<(String, String)> {
    let clean = raw.trim_end_matches(['\\', '/']);
    let lower = clean.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(".zip") {
        let end = search_from + rel + 4;
        let boundary_ok =
            end == clean.len() || clean.as_bytes()[end] == b'\\' || clean.as_bytes()[end] == b'/';
        if boundary_ok {
            let zip_part = &clean[..end];
            if Path::new(zip_part).is_file() {
                let inner = clean[end..]
                    .trim_start_matches(['\\', '/'])
                    .replace('\\', "/");
                return Some((zip_part.to_owned(), inner));
            }
        }
        search_from = end;
    }
    None
}

/// Rejects absolute paths, drive letters, UNC paths, NUL bytes, and `..` traversal components.
pub fn sanitize_entry_path(raw: &str) -> Option<(String, bool)> {
    if raw.contains('\0') {
        return None;
    }
    let is_dir = raw.ends_with('/') || raw.ends_with('\\');
    if raw.starts_with('/') || raw.starts_with('\\') {
        return None;
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return None;
    }
    let mut clean = Vec::new();
    for seg in raw.split(['/', '\\']) {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        clean.push(seg);
    }
    if clean.is_empty() {
        return None;
    }
    Some((clean.join("/"), is_dir))
}

fn dos_to_filetime(dos_date: u16, dos_time: u16) -> u64 {
    if dos_date == 0 && dos_time == 0 {
        return 0;
    }
    let st = SYSTEMTIME {
        wYear: 1980 + ((dos_date >> 9) & 0x7F),
        wMonth: (dos_date >> 5) & 0x0F,
        wDayOfWeek: 0,
        wDay: dos_date & 0x1F,
        wHour: (dos_time >> 11) & 0x1F,
        wMinute: (dos_time >> 5) & 0x3F,
        wSecond: (dos_time & 0x1F) * 2,
        wMilliseconds: 0,
    };
    let mut ft = FILETIME::default();
    // SAFETY: Converting local DOS date/time to Windows FILETIME in a stack struct.
    if unsafe { SystemTimeToFileTime(&raw const st, &raw mut ft) }.is_ok() {
        (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
    } else {
        0
    }
}

fn find_eocd(tail: &[u8]) -> Option<usize> {
    if tail.len() < 22 {
        return None;
    }
    for i in (0..=tail.len() - 22).rev() {
        if tail[i..i + 4] == EOCD_SIG {
            let comment_len = u16::from_le_bytes([tail[i + 20], tail[i + 21]]) as usize;
            if i + 22 + comment_len == tail.len() {
                return Some(i);
            }
        }
    }
    None
}

fn read_zip64_sizes(extra: &[u8], comp32: u64, uncomp32: u64) -> (u64, u64) {
    let (mut comp, mut uncomp) = (comp32, uncomp32);
    let mut off = 0usize;
    while off + 4 <= extra.len() {
        let id = u16::from_le_bytes([extra[off], extra[off + 1]]);
        let sz = u16::from_le_bytes([extra[off + 2], extra[off + 3]]) as usize;
        off += 4;
        if off + sz > extra.len() {
            break;
        }
        if id == 0x0001 {
            let body = &extra[off..off + sz];
            let mut p = 0usize;
            if uncomp32 == 0xFFFF_FFFF && p + 8 <= body.len() {
                uncomp = u64::from_le_bytes(body[p..p + 8].try_into().unwrap());
                p += 8;
            }
            if comp32 == 0xFFFF_FFFF && p + 8 <= body.len() {
                comp = u64::from_le_bytes(body[p..p + 8].try_into().unwrap());
            }
            break;
        }
        off += sz;
    }
    (comp, uncomp)
}

fn resolve_cd_bounds(file: &mut File, eocd: &[u8], eocd_abs: u64) -> Option<(u64, u64, u64)> {
    let disk_entries = u16::from_le_bytes([eocd[8], eocd[9]]);
    let total_entries = u16::from_le_bytes([eocd[10], eocd[11]]);
    let cd_size = u64::from(u32::from_le_bytes(eocd[12..16].try_into().ok()?));
    let cd_off = u64::from(u32::from_le_bytes(eocd[16..20].try_into().ok()?));
    let need_z64 = cd_size == 0xFFFF_FFFF
        || cd_off == 0xFFFF_FFFF
        || total_entries == 0xFFFF
        || disk_entries == 0xFFFF;
    if !need_z64 {
        return Some((cd_off, cd_size, eocd_abs));
    }
    if eocd_abs < 20 {
        return None;
    }
    file.seek(SeekFrom::Start(eocd_abs - 20)).ok()?;
    let mut loc = [0u8; 20];
    file.read_exact(&mut loc).ok()?;
    if loc[0..4] != ZIP64_LOC_SIG {
        return None;
    }
    let z64_off = u64::from_le_bytes(loc[8..16].try_into().ok()?);
    if z64_off.checked_add(56)? > eocd_abs - 20 {
        return None;
    }
    file.seek(SeekFrom::Start(z64_off)).ok()?;
    let mut z64 = [0u8; 56];
    file.read_exact(&mut z64).ok()?;
    if z64[0..4] != ZIP64_EOCD_SIG {
        return None;
    }
    let z64_size = u64::from_le_bytes(z64[40..48].try_into().ok()?);
    let z64_cd_off = u64::from_le_bytes(z64[48..56].try_into().ok()?);
    Some((z64_cd_off, z64_size, z64_off))
}

/// Reads and validates Central Directory entries, rejecting Zip Slip or Zip Bomb payloads.
pub fn read_records(zip_path: &str) -> Result<Vec<ZipRecord>, CoreError> {
    let io_err = |e: std::io::Error| CoreError::InvalidPath(format!("{zip_path}: {e}"));
    let bad = |msg: &str| CoreError::InvalidPath(format!("{zip_path}: {msg}"));
    let mut file = File::open(zip_path).map_err(io_err)?;
    let len = file.metadata().map_err(io_err)?.len();
    let tail_len = len.min(65_557) as usize;
    file.seek(SeekFrom::Start(len - tail_len as u64))
        .map_err(io_err)?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail).map_err(io_err)?;

    let eocd_rel = find_eocd(&tail).ok_or_else(|| bad("invalid ZIP header"))?;
    let eocd = &tail[eocd_rel..];
    let eocd_abs = len - tail_len as u64 + eocd_rel as u64;
    let (cd_off, cd_size, limit_off) = resolve_cd_bounds(&mut file, eocd, eocd_abs)
        .ok_or_else(|| bad("corrupt ZIP central directory"))?;
    if cd_off.saturating_add(cd_size) > limit_off || cd_size > 64 * 1024 * 1024 {
        return Err(bad("corrupt ZIP central directory"));
    }

    file.seek(SeekFrom::Start(cd_off)).map_err(io_err)?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd).map_err(io_err)?;

    let mut off = 0usize;
    let mut total_uncomp: u64 = 0;
    let mut out = Vec::new();
    while off + 46 <= cd.len() {
        if cd[off..off + 4] != CD_SIG {
            return Err(bad("corrupt ZIP entry"));
        }
        let dos_time = u16::from_le_bytes([cd[off + 12], cd[off + 13]]);
        let dos_date = u16::from_le_bytes([cd[off + 14], cd[off + 15]]);
        let comp32 = u64::from(u32::from_le_bytes(
            cd[off + 20..off + 24].try_into().unwrap(),
        ));
        let uncomp32 = u64::from(u32::from_le_bytes(
            cd[off + 24..off + 28].try_into().unwrap(),
        ));
        let name_len = u16::from_le_bytes([cd[off + 28], cd[off + 29]]) as usize;
        let extra_len = u16::from_le_bytes([cd[off + 30], cd[off + 31]]) as usize;
        let comment_len = u16::from_le_bytes([cd[off + 32], cd[off + 33]]) as usize;
        let ext_attrs = u32::from_le_bytes(cd[off + 38..off + 42].try_into().unwrap());
        let next = off + 46 + name_len + extra_len + comment_len;
        if next > cd.len() {
            return Err(bad("truncated ZIP entry"));
        }
        let raw_name = String::from_utf8_lossy(&cd[off + 46..off + 46 + name_len]).into_owned();
        let extra = &cd[off + 46 + name_len..off + 46 + name_len + extra_len];
        let (comp, uncomp) = read_zip64_sizes(extra, comp32, uncomp32);
        off = next;

        let Some((clean_path, slash_dir)) = sanitize_entry_path(&raw_name) else {
            return Err(bad("unsafe ZIP entry path (Zip Slip blocked)"));
        };
        let is_dir = slash_dir || (ext_attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
        if out.len() >= MAX_ZIP_ENTRIES {
            return Err(bad("too many ZIP entries (Zip Bomb blocked)"));
        }
        if !is_dir {
            total_uncomp = total_uncomp
                .checked_add(uncomp)
                .filter(|&sum| sum <= MAX_EXTRACT_BYTES)
                .ok_or_else(|| bad("ZIP uncompressed size limit exceeded (Zip Bomb blocked)"))?;
            if (comp == 0 && uncomp > 0)
                || (uncomp > RATIO_THRESHOLD_BYTES && uncomp / comp.max(1) > MAX_BOMB_RATIO)
            {
                return Err(bad("suspicious ZIP compression ratio (Zip Bomb blocked)"));
            }
        }
        out.push(ZipRecord {
            path: clean_path,
            is_dir,
            size: if is_dir { 0 } else { uncomp },
            compressed: comp,
            modified: dos_to_filetime(dos_date, dos_time),
        });
    }
    Ok(out)
}

/// Validates a ZIP file before invoking `tar.exe` extraction.
pub fn validate_archive(zip_path: &str) -> Result<(), CoreError> {
    let _ = read_records(zip_path)?;
    Ok(())
}

/// Lists direct child entries of `inner_dir` (empty string for archive root) inside `zip_path`.
pub fn list_dir(zip_path: &str, inner_dir: &str) -> Result<Vec<FileEntry>, CoreError> {
    let records = read_records(zip_path)?;
    let prefix = if inner_dir.is_empty() {
        String::new()
    } else {
        format!("{}/", inner_dir.trim_matches('/'))
    };
    let mut map: HashMap<String, FileEntry> = HashMap::new();
    for rec in records {
        let Some(rest) = rec.path.strip_prefix(&prefix) else {
            continue;
        };
        let rest = rest.trim_matches('/');
        if rest.is_empty() {
            continue;
        }
        if let Some((child, _)) = rest.split_once('/') {
            map.entry(child.to_ascii_lowercase())
                .or_insert_with(|| FileEntry {
                    name: child.to_owned(),
                    is_dir: true,
                    size: 0,
                    modified: rec.modified,
                    created: 0,
                    attrs: FILE_ATTRIBUTE_DIRECTORY.0,
                });
        } else {
            let entry = FileEntry {
                name: rest.to_owned(),
                is_dir: rec.is_dir,
                size: rec.size,
                modified: rec.modified,
                created: 0,
                attrs: if rec.is_dir {
                    FILE_ATTRIBUTE_DIRECTORY.0
                } else {
                    FILE_ATTRIBUTE_ARCHIVE.0
                },
            };
            map.insert(rest.to_ascii_lowercase(), entry);
        }
    }
    Ok(map.into_values().collect())
}

#[cfg(test)]
#[path = "zip_vfs_tests.rs"]
mod tests;
