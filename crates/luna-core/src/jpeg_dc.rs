//! Fast DC-only JPEG thumbnail decoder (8-bit baseline Huffman, multi-threaded by DRI restarts,
//! EXIF orientation aware, zero-panic bounds checks). Non-baseline / small images fall back to WIC.
//! Inspired by fast DC-only JPEG thumbnail techniques from rustyfiles (MIT).

#[path = "jpeg_dc_exif.rs"]
mod exif;
#[path = "jpeg_dc_huff.rs"]
mod huff;
#[path = "jpeg_dc_parse.rs"]
mod parse;

pub(crate) use exif::{apply_orientation_bgra, parse_exif_orientation};

use exif::downsample_bgra;
use huff::BitReader;
use parse::{parse_headers, ParsedHeader};

/// Only use DC 1/8 decode for sufficiently large JPEG files (~200 KB); small files use WIC directly.
const MIN_JPEG_BYTES: u64 = 190 * 1024;
const MAX_MCU_GRID: usize = 16_000_000;

/// Decodes a baseline JPEG thumbnail directly from DC coefficients without IDCT or AC dequant.
pub fn try_decode_dc(path: &str, max_w: u32, max_h: u32) -> Option<(u32, u32, Vec<u8>)> {
    let meta = std::fs::metadata(path).ok()?;
    let len = meta.len();
    if !(MIN_JPEG_BYTES..=crate::preview::IMAGE_FILE_LIMIT).contains(&len) {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    try_decode_dc_bytes(&data, max_w, max_h, false)
}

/// Core byte-slice entry point (unit-testable with synthetic or corrupted inputs without panicking).
pub fn try_decode_dc_bytes(
    data: &[u8],
    max_w: u32,
    max_h: u32,
    skip_min_size: bool,
) -> Option<(u32, u32, Vec<u8>)> {
    if !skip_min_size && (data.len() as u64) < MIN_JPEG_BYTES {
        return None;
    }
    let hdr = parse_headers(data)?;
    let (vis_w, vis_h) = if hdr.orient >= 5 {
        (hdr.height, hdr.width)
    } else {
        (hdr.width, hdr.height)
    };
    let (tw, th) = crate::preview::fit_box(vis_w, vis_h, max_w, max_h);
    let (pre_w, pre_h) = if hdr.orient >= 5 { (th, tw) } else { (tw, th) };

    let h_max = usize::from(hdr.comps.iter().map(|c| c.h_samp).max()?);
    let v_max = usize::from(hdr.comps.iter().map(|c| c.v_samp).max()?);
    if h_max == 0 || v_max == 0 {
        return None;
    }
    let mcu_w = (hdr.width as usize).div_ceil(8 * h_max);
    let mcu_h = (hdr.height as usize).div_ceil(8 * v_max);
    let total_mcus = mcu_w.checked_mul(mcu_h)?;
    if total_mcus == 0 || total_mcus > MAX_MCU_GRID {
        return None;
    }
    let dc_w = (hdr.width as usize).div_ceil(8) as u32;
    let dc_h = (hdr.height as usize).div_ceil(8) as u32;
    if dc_w < pre_w || dc_h < pre_h {
        return None;
    }

    let planes = decode_dc_planes(&hdr, mcu_w, total_mcus)?;
    let raw_dc_bgra = planes_to_bgra(&hdr, &planes, mcu_w, h_max, v_max, dc_w, dc_h)?;
    let (sw, sh, scaled) = downsample_bgra(dc_w, dc_h, &raw_dc_bgra, pre_w, pre_h)?;
    Some(apply_orientation_bgra(sw, sh, scaled, hdr.orient))
}

fn decode_dc_planes(
    hdr: &ParsedHeader<'_>,
    mcu_w: usize,
    total_mcus: usize,
) -> Option<Vec<Vec<u8>>> {
    let mut planes: Vec<Vec<u8>> = hdr
        .comps
        .iter()
        .map(|c| vec![128u8; total_mcus * usize::from(c.h_samp) * usize::from(c.v_samp)])
        .collect();

    let ri = usize::from(hdr.restart_interval);
    if ri > 0 && total_mcus > ri {
        let segs = find_restart_segments(hdr.scan_data, ri, total_mcus);
        let seg_sum: usize = segs.iter().map(|s| s.2).sum();
        if segs.len() >= 4 && seg_sum == total_mcus {
            let workers = std::thread::available_parallelism()
                .map_or(2, |n| n.get())
                .clamp(2, 4)
                .min(segs.len());
            let mut decoded: Vec<Vec<Vec<u8>>> = Vec::new();
            let segs_per = segs.len().div_ceil(workers);
            let ok = std::thread::scope(|scope| {
                let mut handles = Vec::new();
                for chunk in segs.chunks(segs_per) {
                    handles.push(scope.spawn(|| decode_restart_chunk(hdr, chunk)));
                }
                for h in handles {
                    match h.join().ok().flatten() {
                        Some(part) => decoded.push(part),
                        None => return false,
                    }
                }
                true
            });
            if !ok {
                return None;
            }
            for (chunk_idx, chunk) in segs.chunks(segs_per).enumerate() {
                let part = &decoded[chunk_idx];
                let first_mcu = chunk[0].1;
                for (ci, comp) in hdr.comps.iter().enumerate() {
                    let hs = usize::from(comp.h_samp);
                    let vs = usize::from(comp.v_samp);
                    let b_per_mcu = hs * vs;
                    for (local_i, &v) in part[ci].iter().enumerate() {
                        let mcu = first_mcu + local_i / b_per_mcu;
                        let blk = local_i % b_per_mcu;
                        let dst_idx = ((mcu / mcu_w) * vs + blk / hs) * (mcu_w * hs)
                            + (mcu % mcu_w) * hs
                            + blk % hs;
                        if let Some(slot) = planes[ci].get_mut(dst_idx) {
                            *slot = v;
                        }
                    }
                }
            }
            return Some(planes);
        }
    }

    let mut br = BitReader::new(hdr.scan_data);
    let mut prev_dc = [0i32; 3];
    for mcu in 0..total_mcus {
        if ri > 0 && mcu > 0 && mcu.is_multiple_of(ri) {
            prev_dc = [0i32; 3];
            br.advance_after_marker()?;
        }
        decode_single_mcu(hdr, &mut br, &mut prev_dc, mcu, mcu_w, &mut planes)?;
    }
    Some(planes)
}

fn decode_single_mcu(
    hdr: &ParsedHeader<'_>,
    br: &mut BitReader<'_>,
    prev_dc: &mut [i32; 3],
    mcu: usize,
    mcu_w: usize,
    planes: &mut [Vec<u8>],
) -> Option<()> {
    let (mx, my) = (mcu % mcu_w, mcu / mcu_w);
    for &ci in &hdr.scan_order {
        let comp = hdr.comps[ci];
        let dc_tbl = hdr.dc_tables[usize::from(comp.dc_tbl)].as_ref()?;
        let ac_tbl = hdr.ac_tables[usize::from(comp.ac_tbl)].as_ref()?;
        let q0 = hdr.q_dc[usize::from(comp.qt_idx)];
        let (hs, vs) = (usize::from(comp.h_samp), usize::from(comp.v_samp));
        for vx in 0..vs {
            for hx in 0..hs {
                let sbits = br.decode_huff(dc_tbl)?;
                let diff = br.receive_extend(sbits)?;
                prev_dc[ci] += diff;
                br.skip_ac(ac_tbl)?;
                let px = ((prev_dc[ci] * q0 + 4) >> 3) + 128;
                let dst = (my * vs + vx) * (mcu_w * hs) + mx * hs + hx;
                if let Some(slot) = planes[ci].get_mut(dst) {
                    *slot = px.clamp(0, 255) as u8;
                }
            }
        }
    }
    Some(())
}

fn decode_restart_chunk(
    hdr: &ParsedHeader<'_>,
    chunk: &[(usize, usize, usize)],
) -> Option<Vec<Vec<u8>>> {
    let total_chunk_mcus: usize = chunk.iter().map(|c| c.2).sum();
    let mut part: Vec<Vec<u8>> = hdr
        .comps
        .iter()
        .map(|c| vec![128u8; total_chunk_mcus * usize::from(c.h_samp) * usize::from(c.v_samp)])
        .collect();
    let mut local_mcu = 0usize;
    for &(byte_off, _, count) in chunk {
        let mut br = BitReader::new(hdr.scan_data.get(byte_off..)?);
        let mut prev_dc = [0i32; 3];
        for _ in 0..count {
            for &ci in &hdr.scan_order {
                let comp = hdr.comps[ci];
                let dc_tbl = hdr.dc_tables[usize::from(comp.dc_tbl)].as_ref()?;
                let ac_tbl = hdr.ac_tables[usize::from(comp.ac_tbl)].as_ref()?;
                let q0 = hdr.q_dc[usize::from(comp.qt_idx)];
                let b_per_mcu = usize::from(comp.h_samp) * usize::from(comp.v_samp);
                for b in 0..b_per_mcu {
                    let sbits = br.decode_huff(dc_tbl)?;
                    let diff = br.receive_extend(sbits)?;
                    prev_dc[ci] += diff;
                    br.skip_ac(ac_tbl)?;
                    let px = ((prev_dc[ci] * q0 + 4) >> 3) + 128;
                    if let Some(slot) = part[ci].get_mut(local_mcu * b_per_mcu + b) {
                        *slot = px.clamp(0, 255) as u8;
                    }
                }
            }
            local_mcu += 1;
        }
    }
    Some(part)
}

fn find_restart_segments(scan: &[u8], ri: usize, total_mcus: usize) -> Vec<(usize, usize, usize)> {
    let mut segs = vec![(0usize, 0usize, ri.min(total_mcus))];
    let (mut i, mut mcu) = (0usize, ri);
    while i + 1 < scan.len() && mcu < total_mcus {
        if scan[i] == 0xFF {
            let nxt = scan[i + 1];
            if (0xD0..=0xD7).contains(&nxt) {
                let take = ri.min(total_mcus - mcu);
                segs.push((i + 2, mcu, take));
                mcu += take;
                i += 2;
                continue;
            }
            if nxt == 0x00 {
                i += 2;
                continue;
            }
            if nxt != 0xFF {
                break;
            }
        }
        i += 1;
    }
    segs
}

fn planes_to_bgra(
    hdr: &ParsedHeader<'_>,
    planes: &[Vec<u8>],
    mcu_w: usize,
    h_max: usize,
    v_max: usize,
    dc_w: u32,
    dc_h: u32,
) -> Option<Vec<u8>> {
    let (w, h) = (dc_w as usize, dc_h as usize);
    let mut out = vec![0u8; w.checked_mul(h)?.checked_mul(4)?];
    if hdr.comps.len() == 1 {
        let (hs, vs) = (
            usize::from(hdr.comps[0].h_samp),
            usize::from(hdr.comps[0].v_samp),
        );
        let stride = mcu_w * hs;
        for by in 0..h {
            let sy = by * vs / v_max;
            for bx in 0..w {
                let yv = *planes[0].get(sy * stride + bx * hs / h_max)?;
                let dst = (by * w + bx) * 4;
                out[dst] = yv;
                out[dst + 1] = yv;
                out[dst + 2] = yv;
                out[dst + 3] = 255;
            }
        }
        return Some(out);
    }
    let (c0, c1, c2) = (hdr.comps[0], hdr.comps[1], hdr.comps[2]);
    let (h0, v0, s0) = (
        usize::from(c0.h_samp),
        usize::from(c0.v_samp),
        mcu_w * usize::from(c0.h_samp),
    );
    let (h1, v1, s1) = (
        usize::from(c1.h_samp),
        usize::from(c1.v_samp),
        mcu_w * usize::from(c1.h_samp),
    );
    let (h2, v2, s2) = (
        usize::from(c2.h_samp),
        usize::from(c2.v_samp),
        mcu_w * usize::from(c2.h_samp),
    );
    for by in 0..h {
        let (row0, row1, row2) = (
            (by * v0 / v_max) * s0,
            (by * v1 / v_max) * s1,
            (by * v2 / v_max) * s2,
        );
        for bx in 0..w {
            let y = i32::from(*planes[0].get(row0 + bx * h0 / h_max)?) << 16;
            let cb = i32::from(*planes[1].get(row1 + bx * h1 / h_max)?) - 128;
            let cr = i32::from(*planes[2].get(row2 + bx * h2 / h_max)?) - 128;
            let r = ((y + 91881 * cr + 32768) >> 16).clamp(0, 255) as u8;
            let g = ((y - 22554 * cb - 46802 * cr + 32768) >> 16).clamp(0, 255) as u8;
            let b = ((y + 116130 * cb + 32768) >> 16).clamp(0, 255) as u8;
            let dst = (by * w + bx) * 4;
            out[dst] = b;
            out[dst + 1] = g;
            out[dst + 2] = r;
            out[dst + 3] = 255;
        }
    }
    Some(out)
}

#[cfg(test)]
#[path = "jpeg_dc_tests.rs"]
mod tests;
