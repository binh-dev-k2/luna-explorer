//! Minimal lossless QOI codec for 4-channel premultiplied BGRA thumbnails.

const QOI_OP_INDEX: u8 = 0x00;
const QOI_OP_DIFF: u8 = 0x40;
const QOI_OP_LUMA: u8 = 0x80;
const QOI_OP_RUN: u8 = 0xC0;
const QOI_OP_RGB: u8 = 0xFE;
const QOI_OP_RGBA: u8 = 0xFF;
const QOI_MAGIC: &[u8; 4] = b"qoif";
const QOI_END: &[u8; 8] = &[0, 0, 0, 0, 0, 0, 0, 1];
const HEADER_LEN: usize = 14;

#[inline]
fn hash(px: [u8; 4]) -> usize {
    (usize::from(px[0]) * 3
        + usize::from(px[1]) * 5
        + usize::from(px[2]) * 7
        + usize::from(px[3]) * 11)
        & 63
}

/// Encodes `width * height * 4` pixel bytes into a lossless QOI stream.
pub fn encode_4ch(width: u32, height: u32, pixels: &[u8]) -> Option<Vec<u8>> {
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if width == 0 || height == 0 || pixels.len() != expected {
        return None;
    }
    let mut out = Vec::with_capacity(HEADER_LEN + expected / 2 + 8);
    out.extend_from_slice(QOI_MAGIC);
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.push(4);
    out.push(0);

    let mut index = [[0u8; 4]; 64];
    let mut prev = [0u8, 0, 0, 255];
    let mut run = 0u8;
    let last_px = expected - 4;

    for (pos, chunk) in pixels.chunks_exact(4).enumerate() {
        let px = [chunk[0], chunk[1], chunk[2], chunk[3]];
        if px == prev {
            run += 1;
            if run == 62 || pos * 4 == last_px {
                out.push(QOI_OP_RUN | (run - 1));
                run = 0;
            }
            continue;
        }
        if run > 0 {
            out.push(QOI_OP_RUN | (run - 1));
            run = 0;
        }
        let idx = hash(px);
        if index[idx] == px {
            out.push(QOI_OP_INDEX | (idx as u8));
        } else {
            index[idx] = px;
            if px[3] == prev[3] {
                let d0 = px[0].wrapping_sub(prev[0]) as i8;
                let d1 = px[1].wrapping_sub(prev[1]) as i8;
                let d2 = px[2].wrapping_sub(prev[2]) as i8;
                let d0_d1 = d0.wrapping_sub(d1);
                let d2_d1 = d2.wrapping_sub(d1);
                if (-2..=1).contains(&d0) && (-2..=1).contains(&d1) && (-2..=1).contains(&d2) {
                    out.push(
                        QOI_OP_DIFF
                            | (((d0 + 2) as u8) << 4)
                            | (((d1 + 2) as u8) << 2)
                            | ((d2 + 2) as u8),
                    );
                } else if (-8..=7).contains(&d0_d1)
                    && (-32..=31).contains(&d1)
                    && (-8..=7).contains(&d2_d1)
                {
                    out.push(QOI_OP_LUMA | ((d1 + 32) as u8));
                    out.push((((d0_d1 + 8) as u8) << 4) | ((d2_d1 + 8) as u8));
                } else {
                    out.push(QOI_OP_RGB);
                    out.extend_from_slice(&px[..3]);
                }
            } else {
                out.push(QOI_OP_RGBA);
                out.extend_from_slice(&px);
            }
        }
        prev = px;
    }
    out.extend_from_slice(QOI_END);
    Some(out)
}

/// Decodes a lossless QOI stream produced by [`encode_4ch`] back into `(width, height, pixels)`.
pub fn decode_4ch(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if data.len() < HEADER_LEN + QOI_END.len() || &data[..4] != QOI_MAGIC {
        return None;
    }
    let width = u32::from_be_bytes(data[4..8].try_into().ok()?);
    let height = u32::from_be_bytes(data[8..12].try_into().ok()?);
    if width == 0 || height == 0 || data[12] != 4 {
        return None;
    }
    let total_px = (width as usize).checked_mul(height as usize)?;
    let byte_len = total_px.checked_mul(4)?;
    let mut pixels = Vec::with_capacity(byte_len);
    let mut index = [[0u8; 4]; 64];
    let mut prev = [0u8, 0, 0, 255];
    let mut p = HEADER_LEN;
    let body_end = data.len().checked_sub(QOI_END.len())?;

    while pixels.len() < byte_len {
        if p >= body_end {
            return None;
        }
        let b1 = data[p];
        p += 1;
        if b1 == QOI_OP_RGB {
            if p + 3 > body_end {
                return None;
            }
            prev = [data[p], data[p + 1], data[p + 2], prev[3]];
            p += 3;
            index[hash(prev)] = prev;
            pixels.extend_from_slice(&prev);
        } else if b1 == QOI_OP_RGBA {
            if p + 4 > body_end {
                return None;
            }
            prev = [data[p], data[p + 1], data[p + 2], data[p + 3]];
            p += 4;
            index[hash(prev)] = prev;
            pixels.extend_from_slice(&prev);
        } else {
            match b1 & 0xC0 {
                QOI_OP_INDEX => {
                    prev = index[(b1 & 0x3F) as usize];
                    pixels.extend_from_slice(&prev);
                }
                QOI_OP_DIFF => {
                    prev[0] = prev[0].wrapping_add(((b1 >> 4) & 0x03).wrapping_sub(2));
                    prev[1] = prev[1].wrapping_add(((b1 >> 2) & 0x03).wrapping_sub(2));
                    prev[2] = prev[2].wrapping_add((b1 & 0x03).wrapping_sub(2));
                    index[hash(prev)] = prev;
                    pixels.extend_from_slice(&prev);
                }
                QOI_OP_LUMA => {
                    if p >= body_end {
                        return None;
                    }
                    let b2 = data[p];
                    p += 1;
                    let vg = (b1 & 0x3F).wrapping_sub(32);
                    let dr_dg = ((b2 >> 4) & 0x0F).wrapping_sub(8);
                    let db_dg = (b2 & 0x0F).wrapping_sub(8);
                    prev[0] = prev[0].wrapping_add(vg.wrapping_add(dr_dg));
                    prev[1] = prev[1].wrapping_add(vg);
                    prev[2] = prev[2].wrapping_add(vg.wrapping_add(db_dg));
                    index[hash(prev)] = prev;
                    pixels.extend_from_slice(&prev);
                }
                _ => {
                    let count = usize::from((b1 & 0x3F) + 1);
                    let remain = (byte_len - pixels.len()) / 4;
                    if count > remain {
                        return None;
                    }
                    for _ in 0..count {
                        pixels.extend_from_slice(&prev);
                    }
                }
            }
        }
    }
    Some((width, height, pixels))
}

#[cfg(test)]
mod tests {
    use super::{decode_4ch, encode_4ch};

    #[test]
    fn round_trips_flat_gradient_and_mixed_alpha() {
        let mut raw = Vec::with_capacity(67 * 43 * 4);
        for y in 0..43u32 {
            for x in 0..67u32 {
                if x < 20 && y < 20 {
                    raw.extend_from_slice(&[12, 34, 56, 255]);
                } else {
                    raw.push(((x * 7 + y * 3) & 0xFF) as u8);
                    raw.push(((y * 11) & 0xFF) as u8);
                    raw.push(((x * 13) & 0xFF) as u8);
                    raw.push(if (x + y) % 5 == 0 { 180 } else { 255 });
                }
            }
        }
        let enc = encode_4ch(67, 43, &raw).expect("encode");
        assert!(enc.len() < raw.len());
        let (w, h, dec) = decode_4ch(&enc).expect("decode");
        assert_eq!((w, h), (67, 43));
        assert_eq!(dec, raw);
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert!(encode_4ch(0, 4, &[]).is_none());
        assert!(encode_4ch(2, 2, &[0u8; 8]).is_none());
        assert!(decode_4ch(b"bad").is_none());
    }
}
