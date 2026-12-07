use super::{
    build, build_with_tags, hit, hit_at, is_current, list_height, scrolled, width_for, ItemKind,
    Section, SideHit, SidebarTag, PAD_DIP, TOGGLE_DIP,
};
use crate::display::{self, Density, Display};
use crate::layout::sidebar_dips;
use luna_core::places::{Drive, DriveKind, Place, PlaceKind};

fn sample() -> (Vec<Place>, Vec<Drive>) {
    let places = vec![Place {
        kind: PlaceKind::Downloads,
        label: "Downloads",
        path: r"C:\Users\u\Downloads".into(),
    }];
    let drives = vec![
        Drive {
            root: r"C:\".into(),
            label: "OS".into(),
            kind: DriveKind::Fixed,
            total: 100,
            free: 5,
        },
        Drive {
            root: r"Z:\".into(),
            label: String::new(),
            kind: DriveKind::Network,
            total: 0,
            free: 0,
        },
    ];
    (places, drives)
}

#[test]
fn pin_zone_is_the_heading_and_the_space_below() {
    let (p, d) = sample();
    let items = build(&p, &[], &d, 1.0, false);
    let heading = &items[1];
    assert!(super::is_pin_zone(&items, heading.top + 1.0));
    assert!(!super::is_pin_zone(&items, items[2].top + 1.0), "a place");
    assert!(super::is_pin_zone(
        &items,
        items.last().unwrap().bottom + 5.0
    ));
}

#[test]
fn scrolling_is_clamped_to_the_content() {
    let (p, d) = sample();
    let items = build(&p, &[], &d, 1.0, false);
    let bottom = items.last().unwrap().bottom;
    let (moved, s) = scrolled(items.clone(), 50.0, bottom - 100.0, 1.0);
    assert_eq!(s, 50.0);
    assert_eq!(moved[0].top, items[0].top - 50.0);
    let (_, s) = scrolled(items.clone(), 9999.0, bottom - 100.0, 1.0);
    assert!((s - (100.0 + PAD_DIP)).abs() < 0.01, "clamped");
    let (_, s) = scrolled(items, 30.0, 5000.0, 1.0);
    assert_eq!(s, 0.0, "fits: no scroll");
}

#[test]
fn builds_sections_recycle_network_and_hits_only_clickable_items() {
    let (p, d) = sample();
    let items = build(&p, &[], &d, 1.0, false);
    assert_eq!(items.len(), 16);
    assert_eq!(
        items[1].kind,
        ItemKind::Section(Section::QuickAccess, false)
    );
    assert_eq!(items[4].label, "OS (C:)");
    assert!(items[4].detail.contains("free of"));
    assert_eq!(items[6].kind, ItemKind::RecycleBin);
    assert_eq!(items[6].label, "Recycle Bin");
    assert_eq!(items[7].kind, ItemKind::Network);
    assert_eq!(items[7].label, "Network");
    assert_eq!(items[8].kind, ItemKind::Section(Section::Tags, false));
    assert_eq!(items[8].label, "Tags");
    assert_eq!(
        items[9].kind,
        ItemKind::Tag("red".into(), luna_core::tags::PALETTE[0])
    );
    assert_eq!(items[15].kind, ItemKind::NewTag);
    assert_eq!(hit(&items, items[1].top + 1.0), None);
    assert_eq!(hit(&items, items[2].top + 1.0), Some(2));
    assert_eq!(hit(&items, items[15].top + 4.0), Some(15));
    assert_eq!(hit(&items, items.last().unwrap().bottom + 50.0), None);
    assert!(items[4].bottom - items[4].top > items[5].bottom - items[5].top);
}

#[test]
fn current_matching_and_width() {
    let (p, d) = sample();
    let items = build(&p, &[], &d, 1.0, false);
    assert!(is_current(&items[4], r"c:"));
    assert!(is_current(&items[2], r"C:\Users\u\Downloads\"));
    assert!(is_current(&items[6], crate::recycle::RECYCLE_BIN));
    assert!(!is_current(&items[1], r"C:\"));
    assert_eq!(width_for(600.0, 1.0, false), 0.0);
    assert_eq!(width_for(600.0, 1.0, true), 0.0);
    assert_eq!(width_for(1200.0, 1.5, false), 330.0);
    assert_eq!(width_for(1200.0, 1.0, true), 52.0);
    assert_eq!(width_for(1200.0, 1.5, true), 78.0);
}

#[test]
fn collapsed_layout_omits_sections_and_toggle_hit_wins() {
    let (p, d) = sample();
    let items = build(&p, &[], &d, 1.0, true);
    assert!(items
        .iter()
        .all(|it| !matches!(it.kind, ItemKind::Section(..))));
    let place_dip = sidebar_dips(Density::Normal).0;
    assert!(items
        .iter()
        .all(|it| (it.bottom - it.top - place_dip).abs() < 0.01));
    assert_eq!(items.len(), 12);
    assert_eq!(items[4].kind, ItemKind::RecycleBin);
    assert_eq!(items[5].kind, ItemKind::Network);
    assert_eq!(
        items[6].kind,
        ItemKind::Tag("red".into(), luna_core::tags::PALETTE[0])
    );

    let sidebar_h = items.last().unwrap().bottom + TOGGLE_DIP;
    assert_eq!(list_height(sidebar_h, 1.0), items.last().unwrap().bottom);
    assert_eq!(
        hit_at(&items, items[0].top + 4.0, sidebar_h, 1.0),
        Some(SideHit::Item(0))
    );
    assert_eq!(
        hit_at(&items, sidebar_h - 10.0, sidebar_h, 1.0),
        Some(SideHit::Toggle)
    );
    let compact_h = items[1].bottom + 10.0;
    assert_eq!(
        hit_at(&items, compact_h - 10.0, compact_h, 1.0),
        Some(SideHit::Toggle),
        "toggle button area must capture clicks even if an item sits below list_height"
    );
    assert_eq!(hit_at(&items, -1.0, sidebar_h, 1.0), None);
}

#[test]
fn collapsing_sections_hides_only_that_section_and_hits_section_header() {
    let (p, d) = sample();
    let default_tags: Vec<SidebarTag> = luna_core::tags::default_tags()
        .into_iter()
        .map(|t| SidebarTag {
            id: t.id,
            name: t.name,
            rgb: t.rgb,
            count: 0,
        })
        .collect();
    let items = build_with_tags(
        &p,
        &[],
        &d,
        &default_tags,
        1.0,
        false,
        Section::QuickAccess.bit(),
    );
    assert_eq!(items[1].kind, ItemKind::Section(Section::QuickAccess, true));
    assert!(items
        .iter()
        .all(|it| !matches!(it.kind, ItemKind::Place(_) | ItemKind::Pinned)));
    assert!(items.iter().any(|it| matches!(it.kind, ItemKind::Drive(_))));
    assert!(items.iter().any(|it| matches!(it.kind, ItemKind::Tag(..))));
    assert_eq!(
        hit_at(&items, items[1].top + 4.0, 800.0, 1.0),
        Some(SideHit::Section(Section::QuickAccess))
    );
    assert_eq!(
        hit_at(&items, items[2].top + 4.0, 800.0, 1.0),
        Some(SideHit::Section(Section::ThisPc))
    );

    let all_mask = Section::QuickAccess.bit() | Section::ThisPc.bit() | Section::Tags.bit();
    let only_headers = build_with_tags(&p, &[], &d, &default_tags, 1.0, false, all_mask);
    assert_eq!(only_headers.len(), 4);
    assert_eq!(only_headers[0].kind, ItemKind::Home);
    assert_eq!(
        only_headers[1].kind,
        ItemKind::Section(Section::QuickAccess, true)
    );
    assert_eq!(
        only_headers[2].kind,
        ItemKind::Section(Section::ThisPc, true)
    );
    assert_eq!(only_headers[3].kind, ItemKind::Section(Section::Tags, true));

    let rail = build_with_tags(&p, &[], &d, &default_tags, 1.0, true, all_mask);
    assert_eq!(rail.len(), 12);

    let custom = vec![
        SidebarTag {
            id: "t1".into(),
            name: "HoaDon".into(),
            rgb: (0, 153, 188),
            count: 3,
        },
        SidebarTag {
            id: "t2".into(),
            name: "Gấp".into(),
            rgb: (227, 0, 140),
            count: 0,
        },
    ];
    let with_custom = build_with_tags(&p, &[], &d, &custom, 1.0, false, 0);
    assert_eq!(with_custom.len(), 12);
    assert_eq!(with_custom[9].label, "HoaDon (3)");
    assert_eq!(
        with_custom[10].kind,
        ItemKind::Tag("t2".into(), (227, 0, 140))
    );
    assert_eq!(with_custom[11].kind, ItemKind::NewTag);
}

#[test]
fn compact_density_shrinks_sidebar_rows() {
    let (p, d) = sample();
    display::set(Display {
        density: Density::Compact,
        ..Display::default()
    });
    let compact = build(&p, &[], &d, 1.0, false);
    display::set(Display::default());
    let normal = build(&p, &[], &d, 1.0, false);
    let (cp, cs, cd) = sidebar_dips(Density::Compact);
    assert!((compact[0].bottom - compact[0].top - cp).abs() < 0.01);
    assert!((compact[1].bottom - compact[1].top - cs).abs() < 0.01);
    assert!((compact[4].bottom - compact[4].top - cd).abs() < 0.01);
    assert!(compact.last().unwrap().bottom < normal.last().unwrap().bottom);
}

#[test]
fn custom_order_visibility_and_wsl_section() {
    use crate::display::SidebarSectionId;
    let (p, d) = sample();
    display::set(Display {
        wsl_available: true,
        sidebar_order: [
            SidebarSectionId::Linux,
            SidebarSectionId::RecycleBin,
            SidebarSectionId::Pinned,
            SidebarSectionId::Drives,
            SidebarSectionId::Network,
            SidebarSectionId::Tags,
        ],
        sidebar_hidden_mask: 1u8 << (SidebarSectionId::Tags as u8),
        ..Display::default()
    });
    let items = build(&p, &[], &d, 1.0, false);
    display::set(Display::default());
    assert_eq!(items[0].kind, ItemKind::Home);
    assert_eq!(items[1].kind, ItemKind::Linux);
    assert_eq!(items[1].path.as_deref(), Some(r"\\wsl$"));
    assert_eq!(items[2].kind, ItemKind::RecycleBin);
    assert!(items.iter().all(|it| !matches!(it.kind, ItemKind::Tag(..))));
}

#[test]
fn builds_favorites_and_marks_missing_items() {
    let (p, d) = sample();
    let pins = vec![(r"D:\gone_dir".to_owned(), true)];
    let favs = vec![
        (r"D:\report.pdf".to_owned(), false, false),
        (r"D:\gone.txt".to_owned(), false, true),
    ];
    let items = super::build_with_extras(&p, &pins, &favs, &d, &[], 1.0, false, 0);
    let gone_pin = items.iter().find(|it| it.kind == ItemKind::Pinned).unwrap();
    assert!(gone_pin.missing);
    assert!(items
        .iter()
        .any(|it| it.kind == ItemKind::Favorite { is_dir: false } && !it.missing));
    assert!(items
        .iter()
        .any(|it| it.kind == ItemKind::Favorite { is_dir: false } && it.missing));

    let devs = vec![luna_core::wpd_path::MtpDevice {
        id: "dev-1".into(),
        name: "Phone".into(),
        kind: luna_core::wpd_path::MtpKind::Phone,
    }];
    let with_mtp = super::build_with_all(&p, &pins, &favs, &d, &devs, &[], 1.0, false, 0);
    assert!(with_mtp.iter().any(|it| it.kind
        == ItemKind::Mtp(luna_core::wpd_path::MtpKind::Phone)
        && it.label == "Phone"));
}
