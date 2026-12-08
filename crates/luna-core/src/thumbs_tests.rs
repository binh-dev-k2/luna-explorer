use super::thumb_fetch::fix_alpha;
use super::{fetch, Request, Want, MAX_QUEUE};
use std::collections::{HashSet, VecDeque};

enum Cmd {
    Batch(Vec<Request>),
    Retain(HashSet<String>),
    Clear,
}

fn apply(queue: &mut VecDeque<Request>, cmd: Cmd) -> Vec<Request> {
    match cmd {
        Cmd::Clear => queue.drain(..).collect(),
        Cmd::Retain(keep) => {
            let (mut dropped, mut i) = (Vec::new(), 0);
            while i < queue.len() {
                if queue[i].want != Want::Thumb || keep.contains(&queue[i].key) {
                    i += 1;
                } else if let Some(r) = queue.remove(i) {
                    dropped.push(r);
                }
            }
            dropped
        }
        Cmd::Batch(batch) => {
            for r in batch.into_iter().rev() {
                queue.push_front(r);
            }
            let excess = queue.len().saturating_sub(MAX_QUEUE);
            (0..excess).filter_map(|_| queue.pop_back()).collect()
        }
    }
}

fn req(k: &str) -> Request {
    Request {
        key: k.into(),
        path: String::new(),
        px: 32,
        want: Want::Icon,
    }
}

#[test]
fn newest_batches_first_and_bounded() {
    let mut q = VecDeque::new();
    assert!(apply(&mut q, Cmd::Batch(vec![req("a"), req("b")])).is_empty());
    apply(&mut q, Cmd::Batch(vec![req("c")]));
    let keys: Vec<_> = q.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys, ["c", "a", "b"]);
    let many = (0..MAX_QUEUE).map(|i| req(&i.to_string())).collect();
    let dropped = apply(&mut q, Cmd::Batch(many));
    assert_eq!(dropped.len(), 3, "the three oldest go");
    assert_eq!(q.len(), MAX_QUEUE);
    assert_eq!(apply(&mut q, Cmd::Clear).len(), MAX_QUEUE);
    assert!(q.is_empty());
}

#[test]
fn retain_cancels_offscreen_thumbs_and_keeps_icons() {
    use std::collections::HashSet;
    let mut t1 = req("t1");
    t1.want = Want::Thumb;
    let mut t2 = req("t2");
    t2.want = Want::Thumb;
    let i1 = req("i1");
    let mut q = VecDeque::from([t1, t2, i1]);
    let keep: HashSet<String> = ["t2".into()].into_iter().collect();
    let dropped = apply(&mut q, Cmd::Retain(keep));
    assert_eq!(dropped.len(), 1);
    assert_eq!(dropped[0].key, "t1");
    let remaining: Vec<_> = q.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(remaining, ["t2", "i1"]);
}

#[test]
fn packs_and_unpacks_cell_box_preserving_square() {
    use super::{pack_box, unpack_box};
    assert_eq!(pack_box(96, 96), 96);
    assert_eq!(unpack_box(96), (96, 96));
    let packed = pack_box(120, 86);
    assert_ne!(packed, 120);
    assert_eq!(unpack_box(packed), (120, 86));
}

#[test]
fn alpha_is_normalized() {
    let mut opaque = vec![10, 20, 30, 0, 40, 50, 60, 0];
    fix_alpha(&mut opaque);
    assert_eq!(opaque, [10, 20, 30, 255, 40, 50, 60, 255]);
    let mut straight = vec![255, 255, 255, 128];
    fix_alpha(&mut straight);
    assert_eq!(straight, [128, 128, 128, 128]);
    let mut pre = vec![100, 100, 100, 128];
    fix_alpha(&mut pre);
    assert_eq!(pre, [100, 100, 100, 128], "already premultiplied");
}

#[test]
fn shell_gives_an_exe_its_own_icon() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    // SAFETY: Test thread initializes its own STA.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let exe = std::env::var("WINDIR").unwrap() + r"\notepad.exe";
    let img = fetch(&exe, 48, Want::Icon).expect("notepad icon");
    assert!(img.width > 0 && img.width <= 48);
    assert_eq!(img.pixels.len(), (img.width * img.height * 4) as usize);
}

#[test]
fn wic_thumbnail_decodes_ico_for_low_il() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    // SAFETY: Test thread initializes its own STA.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let tmp = tempfile::tempdir().unwrap();
    let bmp = tmp.path().join("dot.bmp");
    let mut raw = vec![0u8; 58];
    raw[0..2].copy_from_slice(b"BM");
    raw[2..6].copy_from_slice(&58u32.to_le_bytes());
    raw[10..14].copy_from_slice(&54u32.to_le_bytes());
    raw[14..18].copy_from_slice(&40u32.to_le_bytes());
    raw[18..22].copy_from_slice(&1i32.to_le_bytes());
    raw[22..26].copy_from_slice(&1i32.to_le_bytes());
    raw[26..28].copy_from_slice(&1u16.to_le_bytes());
    raw[28..30].copy_from_slice(&24u16.to_le_bytes());
    raw[54..57].copy_from_slice(&[0x10, 0x20, 0xF0]);
    std::fs::write(&bmp, raw).unwrap();
    let img = fetch(&bmp.to_string_lossy(), 96, Want::Thumb).expect("bmp thumb");
    assert_eq!((img.width, img.height), (1, 1));
    assert_eq!(img.pixels, [0x10, 0x20, 0xF0, 0xFF]);
}
