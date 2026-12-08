//! EXIF orientation parsing, BGRA orientation rotation, and area-average downsampling.

pub(super) fn downsample_bgra(
    src_w: u32,
    src_h: u32,
    src: &[u8],
    dst_w: u32,
    dst_h: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    if src_w == dst_w && src_h == dst_h {
        return Some((dst_w, dst_h, src.to_vec()));
    }
    let (sw, sh, dw, dh) = (
        src_w as usize,
        src_h as usize,
        dst_w as usize,
        dst_h as usize,
    );
    let mut out = vec![0u8; dw.checked_mul(dh)?.checked_mul(4)?];
    for dy in 0..dh {
        let y0 = dy * sh / dh;
        let y1 = ((dy + 1) * sh / dh).max(y0 + 1).min(sh);
        for dx in 0..dw {
            let x0 = dx * sw / dw;
            let x1 = ((dx + 1) * sw / dw).max(x0 + 1).min(sw);
            let (mut sb, mut sg, mut sr, mut cnt) = (0u32, 0u32, 0u32, 0u32);
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = (sy * sw + sx) * 4;
                    sb += u32::from(src[i]);
                    sg += u32::from(src[i + 1]);
                    sr += u32::from(src[i + 2]);
                    cnt += 1;
                }
            }
            let d = (dy * dw + dx) * 4;
            out[d] = (sb / cnt) as u8;
            out[d + 1] = (sg / cnt) as u8;
            out[d + 2] = (sr / cnt) as u8;
            out[d + 3] = 255;
        }
    }
    Some((dst_w, dst_h, out))
}

/// Parses EXIF Orientation tag (`0x0112`, values `1..=8`) from raw TIFF bytes.
pub(crate) fn parse_exif_orientation(tiff: &[u8]) -> Option<u8> {
    if tiff.len() < 8 {
        return None;
    }
    let le = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |o: usize| -> Option<u16> {
        let b: [u8; 2] = tiff.get(o..o + 2)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |o: usize| -> Option<u32> {
        let b: [u8; 4] = tiff.get(o..o + 4)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let ifd0 = usize::try_from(u32_at(4)?).ok()?;
    let n = usize::from(u16_at(ifd0)?);
    for i in 0..n {
        let e = ifd0.checked_add(2)?.checked_add(i.checked_mul(12)?)?;
        if u16_at(e)? == 0x0112 && u16_at(e + 2)? == 3 && u32_at(e + 4)? >= 1 {
            let val = u16_at(e + 8)?;
            if (1..=8).contains(&val) {
                return Some(val as u8);
            }
        }
    }
    None
}

/// Applies EXIF orientation `1..=8` to a premultiplied BGRA pixel buffer.
pub(crate) fn apply_orientation_bgra(
    w: u32,
    h: u32,
    pixels: Vec<u8>,
    orient: u8,
) -> (u32, u32, Vec<u8>) {
    if orient <= 1 || orient > 8 || pixels.len() != (w as usize) * (h as usize) * 4 {
        return (w, h, pixels);
    }
    let (sw, sh) = (w as usize, h as usize);
    let (dw, dh) = if orient >= 5 { (sh, sw) } else { (sw, sh) };
    let mut out = vec![0u8; pixels.len()];
    for y in 0..sh {
        for x in 0..sw {
            let (nx, ny) = match orient {
                2 => (sw - 1 - x, y),
                3 => (sw - 1 - x, sh - 1 - y),
                4 => (x, sh - 1 - y),
                5 => (y, x),
                6 => (sh - 1 - y, x),
                7 => (sh - 1 - y, sw - 1 - x),
                8 => (y, sw - 1 - x),
                _ => (x, y),
            };
            let s = (y * sw + x) * 4;
            let d = (ny * dw + nx) * 4;
            out[d..d + 4].copy_from_slice(&pixels[s..s + 4]);
        }
    }
    (dw as u32, dh as u32, out)
}
