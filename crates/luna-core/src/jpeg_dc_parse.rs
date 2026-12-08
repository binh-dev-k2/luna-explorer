//! JPEG header marker parsing (APP1 EXIF, DQT, DHT, DRI, SOF0, SOS) for DC decoder.

use super::exif::parse_exif_orientation;
use super::huff::HuffTable;

#[derive(Clone, Copy)]
pub(super) struct CompSpec {
    pub id: u8,
    pub h_samp: u8,
    pub v_samp: u8,
    pub qt_idx: u8,
    pub dc_tbl: u8,
    pub ac_tbl: u8,
}

pub(super) struct ParsedHeader<'a> {
    pub width: u32,
    pub height: u32,
    pub orient: u8,
    pub restart_interval: u16,
    pub q_dc: [i32; 4],
    pub dc_tables: [Option<HuffTable>; 4],
    pub ac_tables: [Option<HuffTable>; 4],
    pub comps: Vec<CompSpec>,
    pub scan_order: Vec<usize>,
    pub scan_data: &'a [u8],
}

pub(super) fn parse_headers(data: &[u8]) -> Option<ParsedHeader<'_>> {
    if data.get(0..2) != Some(&[0xFF, 0xD8]) {
        return None;
    }
    let mut pos = 2usize;
    let mut orient = 1u8;
    let mut restart_interval = 0u16;
    let mut q_dc = [1i32; 4];
    let mut dc_tables: [Option<HuffTable>; 4] = [None, None, None, None];
    let mut ac_tables: [Option<HuffTable>; 4] = [None, None, None, None];
    let mut sof: Option<(u32, u32, Vec<CompSpec>)> = None;

    while pos + 1 < data.len() {
        while pos < data.len() && data[pos] != 0xFF {
            pos += 1;
        }
        while pos < data.len() && data[pos] == 0xFF {
            pos += 1;
        }
        let marker = *data.get(pos)?;
        pos += 1;
        if marker == 0xD9 {
            return None;
        }
        if marker == 0x00 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        let seg_len = usize::from(u16::from_be_bytes([*data.get(pos)?, *data.get(pos + 1)?]));
        if seg_len < 2 {
            return None;
        }
        let seg_end = pos.checked_add(seg_len)?;
        let seg = data.get(pos + 2..seg_end)?;
        pos = seg_end;

        match marker {
            0xE1 => {
                if seg.starts_with(b"Exif\0\0") {
                    if let Some(o) = parse_exif_orientation(&seg[6..]) {
                        orient = o;
                    }
                }
            }
            0xDB => parse_dqt(seg, &mut q_dc)?,
            0xC4 => parse_dht(seg, &mut dc_tables, &mut ac_tables)?,
            0xDD => {
                if seg.len() != 2 {
                    return None;
                }
                restart_interval = u16::from_be_bytes([seg[0], seg[1]]);
            }
            0xC0 => sof = Some(parse_sof0(seg)?),
            0xC1..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return None,
            0xDA => {
                let (width, height, mut comps) = sof?;
                let scan_order = parse_sos(seg, &mut comps)?;
                for &ci in &scan_order {
                    if dc_tables[usize::from(comps[ci].dc_tbl)].is_none()
                        || ac_tables[usize::from(comps[ci].ac_tbl)].is_none()
                    {
                        return None;
                    }
                }
                return Some(ParsedHeader {
                    width,
                    height,
                    orient,
                    restart_interval,
                    q_dc,
                    dc_tables,
                    ac_tables,
                    comps,
                    scan_order,
                    scan_data: &data[pos..],
                });
            }
            _ => {}
        }
    }
    None
}

fn parse_dqt(mut seg: &[u8], q_dc: &mut [i32; 4]) -> Option<()> {
    while !seg.is_empty() {
        let info = *seg.first()?;
        let pq = info >> 4;
        let tq = usize::from(info & 0x0F);
        if pq != 0 || tq >= 4 {
            return None;
        }
        let body = seg.get(1..65)?;
        q_dc[tq] = i32::from(body[0]).max(1);
        seg = &seg[65..];
    }
    Some(())
}

fn parse_dht(
    mut seg: &[u8],
    dc: &mut [Option<HuffTable>; 4],
    ac: &mut [Option<HuffTable>; 4],
) -> Option<()> {
    while !seg.is_empty() {
        let info = *seg.first()?;
        let tc = info >> 4;
        let th = usize::from(info & 0x0F);
        if tc > 1 || th >= 4 {
            return None;
        }
        let bits: [u8; 16] = seg.get(1..17)?.try_into().ok()?;
        let count: usize = bits.iter().map(|&b| usize::from(b)).sum();
        let vals = seg.get(17..17 + count)?;
        let tbl = HuffTable::from_dht(&bits, vals)?;
        if tc == 0 {
            dc[th] = Some(tbl);
        } else {
            ac[th] = Some(tbl);
        }
        seg = &seg[17 + count..];
    }
    Some(())
}

fn parse_sof0(seg: &[u8]) -> Option<(u32, u32, Vec<CompSpec>)> {
    if seg.len() < 6 || seg[0] != 8 {
        return None;
    }
    let height = u32::from(u16::from_be_bytes([seg[1], seg[2]]));
    let width = u32::from(u16::from_be_bytes([seg[3], seg[4]]));
    let n = usize::from(seg[5]);
    if width == 0 || height == 0 || !matches!(n, 1 | 3) || seg.len() != 6 + n * 3 {
        return None;
    }
    let mut comps = Vec::with_capacity(n);
    let mut mcu_blocks = 0usize;
    for i in 0..n {
        let base = 6 + i * 3;
        let hv = seg[base + 1];
        let h_samp = hv >> 4;
        let v_samp = hv & 0x0F;
        let qt_idx = seg[base + 2];
        if h_samp == 0 || v_samp == 0 || h_samp > 4 || v_samp > 4 || qt_idx >= 4 {
            return None;
        }
        mcu_blocks += usize::from(h_samp) * usize::from(v_samp);
        comps.push(CompSpec {
            id: seg[base],
            h_samp,
            v_samp,
            qt_idx,
            dc_tbl: 0,
            ac_tbl: 0,
        });
    }
    if mcu_blocks > 10 {
        return None;
    }
    Some((width, height, comps))
}

fn parse_sos(seg: &[u8], comps: &mut [CompSpec]) -> Option<Vec<usize>> {
    let ns = usize::from(*seg.first()?);
    if ns != comps.len() || seg.len() != 4 + ns * 2 {
        return None;
    }
    let mut order = Vec::with_capacity(ns);
    for i in 0..ns {
        let cid = seg[1 + i * 2];
        let tdta = seg[2 + i * 2];
        let td = tdta >> 4;
        let ta = tdta & 0x0F;
        if td >= 4 || ta >= 4 {
            return None;
        }
        let ci = comps.iter().position(|c| c.id == cid)?;
        if order.contains(&ci) {
            return None;
        }
        comps[ci].dc_tbl = td;
        comps[ci].ac_tbl = ta;
        order.push(ci);
    }
    let tail = &seg[1 + ns * 2..];
    if tail[0] != 0 || tail[1] != 63 || tail[2] != 0 {
        return None;
    }
    Some(order)
}
