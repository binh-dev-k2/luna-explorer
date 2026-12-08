//! Binary encoding/decoding (`LUNAIDX2` compact SoA format + backward-compatible `LUNAIDX1`).

use std::path::{Path, PathBuf};

use crate::ntfs_soa::{NameTable, ATTR_TOMBSTONE};
use crate::ntfs_store::{IndexEntry, SearchIndex, VolumeIndex};
use crate::{settings, CoreError};

const MAGIC_V1: &[u8; 8] = b"LUNAIDX1";
const MAGIC_V2: &[u8; 8] = b"LUNAIDX2";

pub fn default_path() -> Option<PathBuf> {
    settings::default_path().and_then(|p| p.parent().map(|d| d.join("search.idx")))
}

pub fn save(idx: &SearchIndex, path: &Path) -> Result<(), CoreError> {
    let shown = path.to_string_lossy().into_owned();
    let io = |_| CoreError::InvalidPath(shown.clone());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let mut buf = Vec::with_capacity(64 * 1024);
    buf.extend_from_slice(MAGIC_V2);
    buf.extend_from_slice(&(idx.volumes.len() as u32).to_le_bytes());
    for vol in &idx.volumes {
        let mut clean = vol.clone();
        clean.compact_tombstones();
        write_str(&mut buf, &clean.drive);
        buf.extend_from_slice(&clean.journal_id.to_le_bytes());
        buf.extend_from_slice(&clean.next_usn.to_le_bytes());
        // NameTable
        buf.extend_from_slice(&(clean.names.offsets.len() as u32).to_le_bytes());
        for &off in &clean.names.offsets {
            buf.extend_from_slice(&off.to_le_bytes());
        }
        buf.extend_from_slice(&(clean.names.data.len() as u32).to_le_bytes());
        buf.extend_from_slice(&clean.names.data);
        // SoA entries
        let n = clean.parent_id.len();
        buf.extend_from_slice(&(n as u32).to_le_bytes());
        for i in 0..n {
            buf.extend_from_slice(&clean.parent_id[i].to_le_bytes());
            buf.extend_from_slice(&clean.name_id[i].to_le_bytes());
            buf.push(clean.attrs[i] & !ATTR_TOMBSTONE);
        }
        // Sorted dir_refs
        buf.extend_from_slice(&(clean.dir_refs.len() as u32).to_le_bytes());
        for &(fref, did) in &clean.dir_refs {
            buf.extend_from_slice(&fref.to_le_bytes());
            buf.extend_from_slice(&did.to_le_bytes());
        }
        // Optional delta extra_refs (only non-empty for small test/delta volumes)
        let extra = clean.extra_refs_snapshot();
        buf.extend_from_slice(&(extra.len() as u32).to_le_bytes());
        for (fref, idx) in extra {
            buf.extend_from_slice(&fref.to_le_bytes());
            buf.extend_from_slice(&idx.to_le_bytes());
        }
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, &buf).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(io)
}

pub fn decode(bytes: &[u8]) -> Option<SearchIndex> {
    if bytes.len() < 12 {
        return None;
    }
    let magic = &bytes[..8];
    if magic == MAGIC_V2 {
        decode_v2(bytes)
    } else if magic == MAGIC_V1 {
        decode_v1(bytes)
    } else {
        None
    }
}

fn decode_v2(bytes: &[u8]) -> Option<SearchIndex> {
    let mut off = 8;
    let vol_count = read_u32(bytes, &mut off)? as usize;
    if vol_count > 64 {
        return None;
    }
    let mut volumes = Vec::with_capacity(vol_count);
    for _ in 0..vol_count {
        let drive = read_str(bytes, &mut off)?;
        let journal_id = read_u64(bytes, &mut off)?;
        let next_usn = read_u64(bytes, &mut off)? as i64;
        let off_len = read_u32(bytes, &mut off)? as usize;
        if off_len == 0 || off_len > 10_000_000 {
            return None;
        }
        let mut offsets = Vec::with_capacity(off_len);
        for _ in 0..off_len {
            offsets.push(read_u32(bytes, &mut off)?);
        }
        let data_len = read_u32(bytes, &mut off)? as usize;
        let data_end = off.checked_add(data_len)?;
        let data = bytes.get(off..data_end)?.to_vec();
        off = data_end;
        if offsets.last().copied().unwrap_or(0) as usize > data.len() {
            return None;
        }
        let names = NameTable { data, offsets };

        let count = read_u32(bytes, &mut off)? as usize;
        if count > 20_000_000 {
            return None;
        }
        let mut parent_id = Vec::with_capacity(count);
        let mut name_id = Vec::with_capacity(count);
        let mut attrs = Vec::with_capacity(count);
        for _ in 0..count {
            parent_id.push(read_u32(bytes, &mut off)?);
            name_id.push(read_u32(bytes, &mut off)?);
            attrs.push(*bytes.get(off)?);
            off += 1;
        }
        let dr_len = read_u32(bytes, &mut off)? as usize;
        let mut dir_refs = Vec::with_capacity(dr_len.min(5_000_000));
        for _ in 0..dr_len {
            let fref = read_u64(bytes, &mut off)?;
            let did = read_u32(bytes, &mut off)?;
            dir_refs.push((fref, did));
        }
        let ex_len = if off < bytes.len() {
            read_u32(bytes, &mut off)? as usize
        } else {
            0
        };
        let mut extra_refs = Vec::with_capacity(ex_len.min(100_000));
        for _ in 0..ex_len {
            let fref = read_u64(bytes, &mut off)?;
            let idx = read_u32(bytes, &mut off)?;
            extra_refs.push((fref, idx));
        }
        let mut vol = VolumeIndex::from_parts(
            drive, journal_id, next_usn, parent_id, name_id, attrs, names, dir_refs,
        );
        vol.restore_extra_refs(extra_refs);
        volumes.push(vol);
    }
    Some(SearchIndex { volumes })
}

fn decode_v1(bytes: &[u8]) -> Option<SearchIndex> {
    let mut off = 8;
    let vol_count = read_u32(bytes, &mut off)? as usize;
    if vol_count > 64 {
        return None;
    }
    let mut volumes = Vec::with_capacity(vol_count);
    for _ in 0..vol_count {
        let drive = read_str(bytes, &mut off)?;
        let journal_id = read_u64(bytes, &mut off)?;
        let next_usn = read_u64(bytes, &mut off)? as i64;
        let count = read_u32(bytes, &mut off)? as usize;
        let mut entries = Vec::with_capacity(count.min(1_000_000));
        for _ in 0..count {
            let file_ref = read_u64(bytes, &mut off)?;
            let parent_ref = read_u64(bytes, &mut off)?;
            let is_dir = *bytes.get(off)? != 0;
            off += 1;
            let name = read_str(bytes, &mut off)?;
            entries.push(IndexEntry {
                file_ref,
                parent_ref,
                is_dir,
                name,
            });
        }
        volumes.push(VolumeIndex::new(drive, journal_id, next_usn, entries));
    }
    Some(SearchIndex { volumes })
}

fn write_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    let len = bytes.len().min(u16::MAX as usize);
    buf.extend_from_slice(&(len as u16).to_le_bytes());
    buf.extend_from_slice(&bytes[..len]);
}

fn read_u32(bytes: &[u8], off: &mut usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let arr: [u8; 4] = bytes.get(*off..end)?.try_into().ok()?;
    *off = end;
    Some(u32::from_le_bytes(arr))
}

fn read_u64(bytes: &[u8], off: &mut usize) -> Option<u64> {
    let end = off.checked_add(8)?;
    let arr: [u8; 8] = bytes.get(*off..end)?.try_into().ok()?;
    *off = end;
    Some(u64::from_le_bytes(arr))
}

fn read_str(bytes: &[u8], off: &mut usize) -> Option<String> {
    let end = off.checked_add(2)?;
    let len = u16::from_le_bytes(bytes.get(*off..end)?.try_into().ok()?) as usize;
    *off = end;
    let str_end = off.checked_add(len)?;
    let slice = bytes.get(*off..str_end)?;
    *off = str_end;
    std::str::from_utf8(slice).ok().map(str::to_owned)
}
