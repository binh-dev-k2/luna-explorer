//! Virtual path encoding/parsing and device descriptors for Windows Portable Devices (MTP/WPD).

use std::path::PathBuf;

pub const MTP_PREFIX: &str = "::mtp\\";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MtpKind {
    Phone,
    Camera,
    Media,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MtpDevice {
    pub id: String,
    pub name: String,
    pub kind: MtpKind,
}

pub fn encode_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '\\' => out.push_str("%5C"),
            '/' => out.push_str("%2F"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn decode_id(enc: &str) -> String {
    let mut out = String::with_capacity(enc.len());
    let b = enc.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            match &b[i + 1..i + 3] {
                b"25" => {
                    out.push('%');
                    i += 3;
                    continue;
                }
                b"5C" | b"5c" => {
                    out.push('\\');
                    i += 3;
                    continue;
                }
                b"2F" | b"2f" => {
                    out.push('/');
                    i += 3;
                    continue;
                }
                _ => {}
            }
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}

pub fn is_mtp_path(path: &str) -> bool {
    path.starts_with(MTP_PREFIX)
}

pub fn device_root(device_id: &str) -> String {
    format!("{MTP_PREFIX}{}", encode_id(device_id))
}

pub fn join_segments(device_id: &str, segs: &[String]) -> String {
    let mut out = device_root(device_id);
    for s in segs {
        if !s.is_empty() {
            out.push('\\');
            out.push_str(s);
        }
    }
    out
}

pub fn parse_mtp_path(path: &str) -> Option<(String, Vec<String>)> {
    let rest = path.strip_prefix(MTP_PREFIX)?;
    let mut it = rest.split('\\');
    let dev_enc = it.next()?;
    if dev_enc.is_empty() {
        return None;
    }
    let segs: Vec<String> = it.filter(|s| !s.is_empty()).map(str::to_owned).collect();
    Some((decode_id(dev_enc), segs))
}

/// Parent virtual MTP path, or `None` when already at the device root.
pub fn parent_mtp_path(path: &str) -> Option<String> {
    let (dev_id, mut segs) = parse_mtp_path(path)?;
    segs.pop()?;
    Some(join_segments(&dev_id, &segs))
}

/// Human-friendly `(label, full_virtual_path)` breadcrumb segments for an MTP path.
pub fn display_crumbs(path: &str, devices: &[MtpDevice]) -> Option<Vec<(String, String)>> {
    let (dev_id, segs) = parse_mtp_path(path)?;
    let dev_label = devices
        .iter()
        .find(|d| d.id.eq_ignore_ascii_case(&dev_id))
        .map(|d| d.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Portable Device".to_owned());
    let mut out = Vec::with_capacity(1 + segs.len());
    out.push((dev_label, device_root(&dev_id)));
    let mut acc = Vec::new();
    for s in segs {
        acc.push(s.clone());
        out.push((s, join_segments(&dev_id, &acc)));
    }
    Some(out)
}

/// Temp path for read-only device previews: `%TEMP%\Luna\portable\<hash_id>\<rel>`.
pub fn temp_readonly_path(device_id: &str, segs: &[String]) -> PathBuf {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in device_id.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let mut p = std::env::temp_dir()
        .join("Luna")
        .join("portable")
        .join(format!("{h:08x}"));
    for s in segs {
        let safe: String = s
            .chars()
            .map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
            .collect();
        if !safe.is_empty() {
            p.push(safe);
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_pnp_device_ids_and_breadcrumbs() {
        let pnp = r"\\?\usb#vid_18d1&pid_4ee1#abc#{6ac27878-a6fa-4155-ba85-f98f491d4f33}";
        let path = join_segments(
            pnp,
            &[
                "Internal shared storage".into(),
                "DCIM".into(),
                "Camera".into(),
            ],
        );
        assert!(is_mtp_path(&path));
        let (dev, segs) = parse_mtp_path(&path).unwrap();
        assert_eq!(dev, pnp);
        assert_eq!(segs, ["Internal shared storage", "DCIM", "Camera"]);
        assert_eq!(
            parent_mtp_path(&path).unwrap(),
            join_segments(pnp, &["Internal shared storage".into(), "DCIM".into()])
        );
        let root = device_root(pnp);
        assert_eq!(parent_mtp_path(&root), None);

        let crumbs = display_crumbs(
            &path,
            &[MtpDevice {
                id: pnp.into(),
                name: "Pixel 8".into(),
                kind: MtpKind::Phone,
            }],
        )
        .unwrap();
        assert_eq!(crumbs[0].0, "Pixel 8");
        assert_eq!(crumbs[3].0, "Camera");

        let tmp = temp_readonly_path(pnp, &["DCIM".into(), "a:b.jpg".into()]);
        assert!(tmp.to_string_lossy().contains("a_b.jpg"));
    }
}
