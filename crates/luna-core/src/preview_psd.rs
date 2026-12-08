//! Adobe Photoshop (`.psd`) composite image decoder & `.ai` PDF-header helper.

use std::fs::File;
use std::io::Read;

const MAX_PSD_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DIM: u32 = 8192;

pub fn is_psd_ext(ext: &str) -> bool {
    ext.eq_ignore_ascii_case("psd")
}

pub fn is_ai_pdf_file(path: &str) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut head = [0u8; 5];
    f.read_exact(&mut head).is_ok() && &head == b"%PDF-"
}

/// Decodes a PSD file's merged composite image (8-bit Grayscale/RGB/RGBA, raw or PackBits RLE)
/// scaled to fit `max_px`, returning premultiplied BGRA pixels.
pub fn load_psd_composite(path: &str, max_px: u32) -> Option<(u32, u32, Vec<u8>)> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if !(26..=MAX_PSD_BYTES).contains(&len) {
        return None;
    }
    let mut data = Vec::with_capacity(len as usize);
    f.read_to_end(&mut data).ok()?;
    decode_psd_bytes(&data, max_px)
}

pub fn decode_psd_bytes(data: &[u8], max_px: u32) -> Option<(u32, u32, Vec<u8>)> {
    if data.len() < 26 || &data[0..4] != b"8BPS" {
        return None;
    }
    let version = u16::from_be_bytes([data[4], data[5]]);
    if version != 1 {
        return None;
    }
    let channels = u16::from_be_bytes([data[12], data[13]]) as usize;
    let h = u32::from_be_bytes([data[14], data[15], data[16], data[17]]);
    let w = u32::from_be_bytes([data[18], data[19], data[20], data[21]]);
    let depth = u16::from_be_bytes([data[22], data[23]]);
    let color_mode = u16::from_be_bytes([data[24], data[25]]);
    if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM || depth != 8 {
        return None;
    }
    // Support Grayscale (1), RGB (3)
    if !matches!(color_mode, 1 | 3) || channels == 0 || channels > 16 {
        return None;
    }
    let mut p = 26usize;
    // Skip Color Mode Data, Image Resources, Layer & Mask Info.
    for _ in 0..3 {
        let len = u32::from_be_bytes(*data.get(p..p + 4)?.first_chunk()?) as usize;
        p = p.checked_add(4 + len)?;
    }
    let comp = u16::from_be_bytes(*data.get(p..p + 2)?.first_chunk()?);
    p += 2;
    let px_count = (w as usize).checked_mul(h as usize)?;
    let need_ch = if color_mode == 1 {
        if channels >= 2 {
            2
        } else {
            1
        }
    } else if channels >= 4 {
        4
    } else {
        3
    };
    let planes = match comp {
        0 => decode_raw_planes(&data[p..], need_ch, px_count)?,
        1 => decode_rle_planes(&data[p..], channels, need_ch, w as usize, h as usize)?,
        _ => return None,
    };
    let bgra = planes_to_bgra(&planes, color_mode, w as usize, h as usize);
    Some(downsample_bgra(w, h, &bgra, max_px.max(1)))
}

fn decode_raw_planes(src: &[u8], need_ch: usize, px_count: usize) -> Option<Vec<Vec<u8>>> {
    let mut out = Vec::with_capacity(need_ch);
    for c in 0..need_ch {
        let s = c.checked_mul(px_count)?;
        let e = s.checked_add(px_count)?;
        out.push(src.get(s..e)?.to_vec());
    }
    Some(out)
}

fn decode_rle_planes(
    src: &[u8],
    total_ch: usize,
    need_ch: usize,
    w: usize,
    h: usize,
) -> Option<Vec<Vec<u8>>> {
    let scanlines = total_ch.checked_mul(h)?;
    let counts_bytes = scanlines.checked_mul(2)?;
    if src.len() < counts_bytes {
        return None;
    }
    let mut off = counts_bytes;
    let mut out = vec![vec![0u8; w * h]; need_ch];
    for c in 0..total_ch {
        for y in 0..h {
            let idx = c * h + y;
            let n = u16::from_be_bytes([src[idx * 2], src[idx * 2 + 1]]) as usize;
            let line = src.get(off..off.checked_add(n)?)?;
            off += n;
            if let Some(plane) = out.get_mut(c) {
                unpack_packbits(line, &mut plane[y * w..(y + 1) * w]);
            }
        }
    }
    Some(out)
}

fn unpack_packbits(src: &[u8], dst: &mut [u8]) {
    let (mut si, mut di) = (0usize, 0usize);
    while si < src.len() && di < dst.len() {
        let hdr = src[si] as i8;
        si += 1;
        if hdr >= 0 {
            let cnt = (hdr as usize + 1).min(src.len() - si).min(dst.len() - di);
            dst[di..di + cnt].copy_from_slice(&src[si..si + cnt]);
            si += cnt;
            di += cnt;
        } else if hdr != -128 {
            let cnt = ((-i16::from(hdr) + 1) as usize).min(dst.len() - di);
            if let Some(&b) = src.get(si) {
                dst[di..di + cnt].fill(b);
                si += 1;
                di += cnt;
            }
        }
    }
}

fn planes_to_bgra(planes: &[Vec<u8>], color_mode: u16, w: usize, h: usize) -> Vec<u8> {
    let n = w * h;
    let mut bgra = vec![0u8; n * 4];
    if color_mode == 1 {
        let g = &planes[0];
        let a = planes.get(1);
        for i in 0..n {
            let alpha = a.map_or(255u8, |v| v[i]);
            let val = ((u16::from(g[i]) * u16::from(alpha) + 127) / 255) as u8;
            bgra[i * 4..i * 4 + 4].copy_from_slice(&[val, val, val, alpha]);
        }
    } else {
        let (r, gr, b) = (&planes[0], &planes[1], &planes[2]);
        let a = planes.get(3);
        for i in 0..n {
            let alpha = a.map_or(255u8, |v| v[i]);
            let pm = |ch: u8| ((u16::from(ch) * u16::from(alpha) + 127) / 255) as u8;
            bgra[i * 4..i * 4 + 4].copy_from_slice(&[pm(b[i]), pm(gr[i]), pm(r[i]), alpha]);
        }
    }
    bgra
}

fn downsample_bgra(w: u32, h: u32, bgra: &[u8], max_px: u32) -> (u32, u32, Vec<u8>) {
    let (tw, th) = crate::preview::fit_box(w, h, max_px, max_px);
    if tw == w && th == h {
        return (w, h, bgra.to_vec());
    }
    let mut out = vec![0u8; (tw * th * 4) as usize];
    for y in 0..th {
        let sy = (u64::from(y) * u64::from(h) / u64::from(th)) as usize;
        for x in 0..tw {
            let sx = (u64::from(x) * u64::from(w) / u64::from(tw)) as usize;
            let src_i = (sy * w as usize + sx) * 4;
            let dst_i = (y as usize * tw as usize + x as usize) * 4;
            out[dst_i..dst_i + 4].copy_from_slice(&bgra[src_i..src_i + 4]);
        }
    }
    (tw, th, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_raw_and_rle_rgb_psd() {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"8BPS\x00\x01\x00\x00\x00\x00\x00\x00");
        raw.extend_from_slice(&3u16.to_be_bytes());
        raw.extend_from_slice(&1u32.to_be_bytes());
        raw.extend_from_slice(&2u32.to_be_bytes());
        raw.extend_from_slice(&8u16.to_be_bytes());
        raw.extend_from_slice(&3u16.to_be_bytes());
        raw.extend_from_slice(&[0; 12]); // 3 section lengths = 0
        raw.extend_from_slice(&0u16.to_be_bytes()); // raw
        raw.extend_from_slice(&[255, 0, 0, 255, 0, 0]); // R, G, B for (2x1)
        let (w, h, px) = decode_psd_bytes(&raw, 512).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(&px[0..4], &[0, 0, 255, 255]);
        assert_eq!(&px[4..8], &[0, 255, 0, 255]);

        let mut rle = raw[..raw.len() - 8].to_vec();
        rle.extend_from_slice(&1u16.to_be_bytes()); // RLE
        rle.extend_from_slice(&3u16.to_be_bytes()); // R len
        rle.extend_from_slice(&3u16.to_be_bytes()); // G len
        rle.extend_from_slice(&3u16.to_be_bytes()); // B len
        rle.extend_from_slice(&[1, 255, 0, 1, 0, 255, 1, 0, 0]);
        let (_, _, px2) = decode_psd_bytes(&rle, 512).unwrap();
        assert_eq!(px2, px);
    }
}
