use super::{build, greeting, hit, CardKind, Input};
use luna_core::places::{Drive, DriveKind, Place, PlaceKind};
use luna_core::recent::RecentItem;
use luna_core::wpd_path::{MtpDevice, MtpKind};

fn input<'a>(places: &'a [Place], drives: &'a [Drive], recent: &'a [RecentItem]) -> Input<'a> {
    Input {
        places,
        favorites: &[],
        drives,
        devices: &[],
        recent,
        now: 1_000_000_000_000,
    }
}

fn sample() -> (Vec<Place>, Vec<Drive>, Vec<RecentItem>) {
    let places = (0..6)
        .map(|i| Place {
            kind: PlaceKind::Desktop,
            label: "Desktop",
            path: format!(r"C:\p{i}"),
        })
        .collect();
    let drives = vec![Drive {
        root: r"C:\".into(),
        label: "OS".into(),
        kind: DriveKind::Fixed,
        total: 10,
        free: 1,
    }];
    let recent = (0..30)
        .map(|i| RecentItem {
            name: format!("f{i}.txt"),
            target: format!(r"D:\docs\f{i}.txt"),
            is_dir: false,
            used: 1,
        })
        .collect();
    (places, drives, recent)
}

#[test]
fn wide_layout_puts_drives_beside_pinned_and_limits_recent_to_height() {
    let (p, d, r) = sample();
    let (cards, sections) = build(&input(&p, &d, &r), 1400.0, 900.0, 1.0);
    let drive = cards
        .iter()
        .find(|c| matches!(c.kind, CardKind::Drive(_)))
        .unwrap();
    assert!(drive.rect.0 > cards[0].rect.2, "drives right of pinned");
    let recent: Vec<_> = cards
        .iter()
        .filter(|c| matches!(c.kind, CardKind::Recent { .. }))
        .collect();
    assert!(
        !recent.is_empty() && recent.len() < 30,
        "recent rows clipped to the window"
    );
    assert!(recent.last().unwrap().rect.3 <= 900.0);
    assert_eq!(recent[0].detail, r"D:\docs");
    assert_eq!(sections.len(), 3);
}

#[test]
fn narrow_layout_stacks_and_hits() {
    let (p, d, r) = sample();
    let (cards, _) = build(&input(&p, &d, &r), 700.0, 2000.0, 1.0);
    let drive = cards
        .iter()
        .position(|c| matches!(c.kind, CardKind::Drive(_)))
        .unwrap();
    assert!(cards[drive].rect.1 > cards[5].rect.3, "drives below pinned");
    let c = &cards[drive];
    assert_eq!(
        hit(
            &cards,
            (c.rect.0 + c.rect.2) / 2.0,
            (c.rect.1 + c.rect.3) / 2.0
        ),
        Some(drive)
    );
    assert_eq!(super::parent_label(r"D:\Download"), r"D:\");
    assert_eq!(super::parent_label(r"D:\a\b.txt"), r"D:\a");
    assert_eq!(greeting(9), "Good morning");
    assert_eq!(greeting(20), "Good evening");
}

#[test]
fn home_includes_mtp_devices_and_missing_favorites() {
    let (p, d, r) = sample();
    let devices = vec![MtpDevice {
        id: r"\\?\usb#phone".into(),
        name: "Pixel 8".into(),
        kind: MtpKind::Phone,
    }];
    let favs = vec![(r"D:\missing.pdf".into(), false, true)];
    let inp = Input {
        places: &p,
        favorites: &favs,
        drives: &d,
        devices: &devices,
        recent: &r,
        now: 1_000_000_000_000,
    };
    let (cards, sections) = build(&inp, 1400.0, 1200.0, 1.0);
    assert!(cards
        .iter()
        .any(|c| matches!(c.kind, CardKind::Mtp(MtpKind::Phone)) && c.label == "Pixel 8"));
    assert!(cards
        .iter()
        .any(|c| matches!(c.kind, CardKind::Favorite { is_dir: false }) && c.missing));
    assert!(sections.iter().any(|s| s.title == "Favorites"));
}
