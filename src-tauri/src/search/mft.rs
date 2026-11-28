pub use super::mft_io::{
    get_ntfs_volume_data, io_err, open_volume_read, read_mft_record_via_fsctl, stream_mft_volume,
    win32_err_code, MftStreamStats, VolumeHandle, USA_STRIDE,
};
use crate::fs::list::filetime_to_unix_ms;
use windows::Win32::Foundation::FILETIME;

pub(crate) const FRN_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;
const FILE_ATTR_REPARSE: u32 = 0x0000_0400;
const FILE_ATTR_RECALL_DATA: u32 = 0x0040_0000;

/// NTFS volume geometry and `$MFT` location returned by `FSCTL_GET_NTFS_VOLUME_DATA`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NtfsVolumeInfo {
    pub bytes_per_sector: u32,
    pub bytes_per_cluster: u32,
    pub bytes_per_record: u32,
    pub mft_start_lcn: u64,
    pub mft_valid_data_length: u64,
}

impl NtfsVolumeInfo {
    /// Estimates the number of `$MFT` records covered by valid data length.
    pub fn estimated_records(&self) -> usize {
        if self.bytes_per_record == 0 {
            0
        } else {
            (self.mft_valid_data_length / u64::from(self.bytes_per_record)) as usize
        }
    }
}

/// Contiguous cluster extent decoded from a non-resident NTFS `$DATA` attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataRun {
    pub lcn: u64,
    pub cluster_count: u64,
}

/// Parsed fields extracted from a single NTFS `$MFT` `FILE` record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedMftRecord {
    pub frn: u64,
    pub base_frn: u64,
    pub parent_frn: u64,
    pub name: String,
    pub in_use: bool,
    pub is_dir: bool,
    pub is_reparse: bool,
    pub is_cloud: bool,
    pub size: u64,
    pub allocated: u64,
    pub modified: i64,
    pub data_runs: Vec<DataRun>,
}

fn ntfs_ticks_to_unix_ms(ticks: i64) -> i64 {
    if ticks <= 0 {
        return 0;
    }
    let u = ticks as u64;
    filetime_to_unix_ms(FILETIME {
        dwLowDateTime: u as u32,
        dwHighDateTime: (u >> 32) as u32,
    })
}

pub(crate) fn le_u16(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(off..off.checked_add(2)?)?.try_into().ok()?,
    ))
}
pub(crate) fn le_u32(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(off..off.checked_add(4)?)?.try_into().ok()?,
    ))
}
pub(crate) fn le_u64(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        b.get(off..off.checked_add(8)?)?.try_into().ok()?,
    ))
}
pub(crate) fn le_i64(b: &[u8], off: usize) -> Option<i64> {
    Some(i64::from_le_bytes(
        b.get(off..off.checked_add(8)?)?.try_into().ok()?,
    ))
}

/// Applies the NTFS Update Sequence Array (USA) fixup to an in-memory MFT record.
pub fn apply_fixup(record: &mut [u8], stride: usize) -> bool {
    if stride < 512 || record.len() < 8 {
        return false;
    }
    let (Some(usa_off), Some(usa_cnt)) = (
        le_u16(record, 4).map(usize::from),
        le_u16(record, 6).map(usize::from),
    ) else {
        return false;
    };
    let Some(usa_end) = usa_cnt.checked_mul(2).and_then(|n| usa_off.checked_add(n)) else {
        return false;
    };
    let Some(sec_end) = usa_cnt.checked_sub(1).and_then(|n| n.checked_mul(stride)) else {
        return false;
    };
    if usa_cnt < 2 || usa_end > record.len() || sec_end > record.len() {
        return false;
    }
    let usn = [record[usa_off], record[usa_off + 1]];
    for idx in 1..usa_cnt {
        let (tail, fix) = (idx * stride - 2, usa_off + idx * 2);
        if record[tail] != usn[0] || record[tail + 1] != usn[1] {
            return false;
        }
        (record[tail], record[tail + 1]) = (record[fix], record[fix + 1]);
    }
    true
}

/// Decodes an NTFS non-resident mapping pairs byte stream into physical cluster runs.
pub fn decode_data_runs(bytes: &[u8]) -> Vec<DataRun> {
    let (mut runs, mut pos, mut cur_lcn) = (Vec::new(), 0usize, 0i64);
    while let Some(&hdr) = bytes.get(pos) {
        if hdr == 0 {
            break;
        }
        let (len_sz, off_sz) = (usize::from(hdr & 0x0F), usize::from(hdr >> 4));
        let Some(off_pos) = pos.checked_add(1).and_then(|p| p.checked_add(len_sz)) else {
            break;
        };
        let Some(next_pos) = off_pos.checked_add(off_sz) else {
            break;
        };
        if len_sz == 0 || len_sz > 8 || off_sz > 8 || next_pos > bytes.len() {
            break;
        }
        let mut cnt_buf = [0u8; 8];
        cnt_buf[..len_sz].copy_from_slice(&bytes[pos + 1..off_pos]);
        let cluster_count = u64::from_le_bytes(cnt_buf);
        pos = next_pos;
        if off_sz == 0 {
            continue;
        }
        let fill = if (bytes[off_pos + off_sz - 1] & 0x80) != 0 {
            0xFF
        } else {
            0x00
        };
        let mut delta_buf = [fill; 8];
        delta_buf[..off_sz].copy_from_slice(&bytes[off_pos..next_pos]);
        let Some(next_lcn) = cur_lcn
            .checked_add(i64::from_le_bytes(delta_buf))
            .filter(|&v| v >= 0)
        else {
            break;
        };
        cur_lcn = next_lcn;
        if cluster_count > 0 {
            runs.push(DataRun {
                lcn: cur_lcn as u64,
                cluster_count,
            });
        }
    }
    runs
}

#[derive(Default)]
struct AttrAccum {
    parent_frn: u64,
    name: String,
    best_is_dos: Option<bool>,
    is_reparse: bool,
    is_cloud: bool,
    size: u64,
    raw_alloc: u64,
    modified: i64,
    data_runs: Vec<DataRun>,
}

fn parse_file_name(val: &[u8], acc: &mut AttrAccum) {
    let (Some(p_raw), Some(fn_attrs)) = (le_u64(val, 0), le_u32(val, 56)) else {
        return;
    };
    acc.is_reparse |= (fn_attrs & FILE_ATTR_REPARSE) != 0;
    acc.is_cloud |= (fn_attrs & FILE_ATTR_RECALL_DATA) != 0;
    let (Some(&nlen), Some(&ns)) = (val.get(64), val.get(65)) else {
        return;
    };
    let Some(raw) = usize::from(nlen)
        .checked_mul(2)
        .and_then(|n| 66usize.checked_add(n))
        .and_then(|e| val.get(66..e))
    else {
        return;
    };
    let is_dos = ns == 2;
    if acc.best_is_dos.is_none() || (acc.best_is_dos == Some(true) && !is_dos) {
        let units: Vec<u16> = raw
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        (acc.name, acc.parent_frn, acc.best_is_dos) = (
            String::from_utf16_lossy(&units),
            p_raw & FRN_MASK,
            Some(is_dos),
        );
    }
}

fn parse_data_attr(attr: &[u8], collect_runs: bool, acc: &mut AttrAccum) {
    if attr.get(9).copied().unwrap_or(1) != 0 {
        return;
    }
    if attr[8] == 0 {
        if let Some(sz) = le_u32(attr, 16) {
            (acc.size, acc.raw_alloc) = (u64::from(sz), 0);
        }
        return;
    }
    let (Some(low_vcn), Some(map_off)) = (le_i64(attr, 16), le_u16(attr, 32).map(usize::from))
    else {
        return;
    };
    if low_vcn == 0 && attr.len() >= 56 {
        let (flags, comp) = (le_u16(attr, 12).unwrap_or(0), le_u16(attr, 34).unwrap_or(0));
        acc.size = le_u64(attr, 48).unwrap_or(acc.size);
        let a_off = if comp > 0 && (flags & 0x8001) != 0 && map_off >= 72 && attr.len() >= 72 {
            64
        } else {
            40
        };
        acc.raw_alloc = le_u64(attr, a_off).unwrap_or(acc.raw_alloc);
    }
    if collect_runs && map_off < attr.len() {
        acc.data_runs.extend(decode_data_runs(&attr[map_off..]));
    }
}

fn parse_attr(attr_type: u32, attr: &[u8], collect_runs: bool, acc: &mut AttrAccum) {
    if attr_type == 0x80 {
        parse_data_attr(attr, collect_runs, acc);
        return;
    }
    if attr[8] != 0 {
        return;
    }
    let (Some(vlen), Some(voff)) = (
        le_u32(attr, 16).map(|n| n as usize),
        le_u16(attr, 20).map(usize::from),
    ) else {
        return;
    };
    let Some(val) = voff.checked_add(vlen).and_then(|end| attr.get(voff..end)) else {
        return;
    };
    if attr_type == 0x10 {
        if let Some(m) = le_i64(val, 8) {
            acc.modified = ntfs_ticks_to_unix_ms(m);
        }
        if let Some(a) = le_u32(val, 32) {
            acc.is_reparse |= (a & FILE_ATTR_REPARSE) != 0;
            acc.is_cloud |= (a & FILE_ATTR_RECALL_DATA) != 0;
        }
    } else if attr_type == 0x30 {
        parse_file_name(val, acc);
    }
}

/// Parses a fixup-applied NTFS `FILE` record buffer into structured metadata.
pub fn parse_mft_record(record: &[u8], frn_hint: u64) -> Option<ParsedMftRecord> {
    if record.len() < 48 || record.get(0..4)? != b"FILE" {
        return None;
    }
    let frn = frn_hint & FRN_MASK;
    let (mut off, flags, base_frn) = (
        usize::from(le_u16(record, 20)?),
        le_u16(record, 22)?,
        le_u64(record, 32)? & FRN_MASK,
    );
    let mut acc = AttrAccum::default();
    while off + 16 <= record.len() {
        let attr_type = le_u32(record, off)?;
        if attr_type == 0xFFFF_FFFF {
            break;
        }
        let attr_len = le_u32(record, off + 4)? as usize;
        let Some(end) = off
            .checked_add(attr_len)
            .filter(|&e| attr_len >= 16 && e <= record.len())
        else {
            break;
        };
        parse_attr(attr_type, &record[off..end], frn == 0, &mut acc);
        off = end;
    }
    Some(ParsedMftRecord {
        frn,
        base_frn,
        parent_frn: acc.parent_frn,
        name: acc.name,
        in_use: (flags & 0x0001) != 0,
        is_dir: (flags & 0x0002) != 0,
        is_reparse: acc.is_reparse,
        is_cloud: acc.is_cloud,
        size: acc.size,
        allocated: if acc.is_cloud { 0 } else { acc.raw_alloc },
        modified: acc.modified,
        data_runs: acc.data_runs,
    })
}
