use super::*;

fn build_synthetic_baseline_jpeg(w: u16, h: u16, restart: u16, orient: Option<u8>) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8];
    if let Some(o) = orient {
        let mut exif = b"Exif\0\0II".to_vec();
        exif.extend_from_slice(&42u16.to_le_bytes());
        exif.extend_from_slice(&8u32.to_le_bytes());
        exif.extend_from_slice(&1u16.to_le_bytes());
        exif.extend_from_slice(&0x0112u16.to_le_bytes());
        exif.extend_from_slice(&3u16.to_le_bytes());
        exif.extend_from_slice(&1u32.to_le_bytes());
        exif.extend_from_slice(&u32::from(o).to_le_bytes());
        exif.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&exif);
    }
    // DQT table 0 with value 1
    out.extend_from_slice(&[0xFF, 0xDB, 0x00, 67, 0x00]);
    out.extend_from_slice(&[1u8; 64]);
    if restart > 0 {
        out.extend_from_slice(&[0xFF, 0xDD, 0x00, 0x04]);
        out.extend_from_slice(&restart.to_be_bytes());
    }
    // SOF0 1-comp grayscale 8-bit 1x1
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 11, 8]);
    out.extend_from_slice(&h.to_be_bytes());
    out.extend_from_slice(&w.to_be_bytes());
    out.extend_from_slice(&[1, 1, 0x11, 0]);
    // DHT DC table 0: sym 0 = len 1 (0), sym 8 = len 1 (1)
    out.extend_from_slice(&[0xFF, 0xC4, 0x00, 21, 0x00]);
    out.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&[0, 8]);
    // DHT AC table 0: sym 0 (EOB) = len 1 (0)
    out.extend_from_slice(&[0xFF, 0xC4, 0x00, 20, 0x10]);
    out.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&[0]);
    // SOS
    out.extend_from_slice(&[0xFF, 0xDA, 0x00, 8, 1, 1, 0x00, 0, 63, 0]);
    // Encode 4 MCUs: all DC=0, EOB -> bit '0' for DC0 + bit '0' for EOB
    // Wait: if restart=1, emit RST0..RST2 every MCU; each MCU byte 0x00 (top bits 0,0 padded with 0s).
    let bw = usize::from(w).div_ceil(8);
    let bh = usize::from(h).div_ceil(8);
    let n = bw * bh;
    for m in 0..n {
        if restart > 0 && m > 0 && m % usize::from(restart) == 0 {
            out.push(0xFF);
            out.push(0xD0 + ((m / usize::from(restart) - 1) & 7) as u8);
        }
        out.push(0x00);
    }
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

#[test]
fn decodes_synthetic_dc_with_restarts_and_exif_orientation() {
    let jpg = build_synthetic_baseline_jpeg(64, 32, 4, Some(6));
    let (w, h, px) = try_decode_dc_bytes(&jpg, 8, 8, true).unwrap();
    // 64x32 with orient=6 (Rot90) -> visual 32x64, fit inside 8x8 -> (4, 8)
    assert_eq!((w, h), (4, 8));
    assert_eq!(px.len(), 4 * 8 * 4);
    assert_eq!(px[0], 128);
    assert_eq!(px[3], 255);
}

#[test]
fn handles_corrupt_truncated_and_malformed_jpegs_without_panic() {
    let valid = build_synthetic_baseline_jpeg(64, 64, 0, None);
    // All prefixes truncated
    for len in 0..valid.len() {
        let _ = try_decode_dc_bytes(&valid[..len], 16, 16, true);
    }
    // Single-byte corruptions across entire file
    for i in 0..valid.len() {
        for bad in [0x00u8, 0xFF, 0xC2, 0xFE] {
            let mut copy = valid.clone();
            copy[i] = bad;
            let _ = try_decode_dc_bytes(&copy, 16, 16, true);
        }
    }
    // Garbage buffer & huge SOF dimensions
    let _ = try_decode_dc_bytes(&[0u8; 512], 16, 16, true);
    let huge = build_synthetic_baseline_jpeg(65000, 65000, 0, None);
    assert!(try_decode_dc_bytes(&huge, 64, 64, true).is_none());
}
