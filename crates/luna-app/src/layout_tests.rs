use super::{button_x, columns, header_column, hit_test, Button, Hit};
use crate::columns::Col;
use crate::display::{self, Density, Display};
use luna_core::sort::SortKey;

#[test]
fn sort_chips_are_ordered_and_hit() {
    let chips = super::sort_chips(1.0);
    assert!(chips.windows(2).all(|w| w[0].3 < w[1].2));
    assert_eq!(
        super::sort_chip_at(chips[2].2 + 1.0, 1.0),
        Some(SortKey::Type)
    );
    assert_eq!(super::sort_chip_at(10.0, 1.0), None);
}

#[test]
fn buttons_and_crumbs_hit() {
    let (a, b) = button_x(1, 1.0);
    assert_eq!(
        hit_test((a + b) / 2.0, 20.0, 1200.0, 1.0, &[]),
        Hit::Button(Button::Forward)
    );
    assert_eq!(
        hit_test(300.0, 20.0, 1200.0, 1.0, &[(250.0, 320.0)]),
        Hit::Crumb(0)
    );
    assert_eq!(
        hit_test(600.0, 20.0, 1200.0, 1.0, &[(250.0, 320.0)]),
        Hit::Address,
        "empty bar space types a path"
    );
    let (sa, sb) = super::search_box_x(1200.0, 1.0);
    assert_eq!(
        hit_test((sa + sb) / 2.0, 20.0, 1200.0, 1.0, &[]),
        Hit::Search
    );
    assert!(sb < super::help_button_x(1200.0, 1.0).0);
    assert!(super::help_button_x(1200.0, 1.0).1 <= super::theme_button_x(1200.0, 1.0).0);
}

#[test]
fn header_list_and_scrollbar_regions() {
    let c = columns(1200.0, 1.0);
    assert_eq!(
        header_column(c.get(Col::Size).unwrap().0 + 5.0, 1200.0, 1.0),
        Some(SortKey::Size)
    );
    assert_eq!(header_column(60.0, 1200.0, 1.0), Some(SortKey::Name));
    assert_eq!(
        hit_test(24.0, 65.0, 1200.0, 1.0, &[]),
        Hit::ActionBar(crate::actionbar::Action::Cut)
    );
    assert_eq!(
        hit_test(
            c.get(Col::Modified).unwrap().0 + 1.0,
            95.0,
            1200.0,
            1.0,
            &[]
        ),
        Hit::Header(SortKey::Modified)
    );
    assert_eq!(hit_test(500.0, 300.0, 1200.0, 1.0, &[]), Hit::List);
    assert_eq!(hit_test(700.0, 65.0, 1200.0, 1.0, &[]), Hit::Nothing);
    assert_eq!(hit_test(1195.0, 300.0, 1200.0, 1.0, &[]), Hit::Scrollbar);
}

#[test]
fn row_height_scales_by_density_and_dpi() {
    for (s, exp_n, exp_c) in [
        (1.0, 32.0, 26.0),
        (1.25, 40.0, 33.0),
        (1.5, 48.0, 39.0),
        (2.0, 64.0, 52.0),
    ] {
        assert_eq!(super::row_height_px(Density::Normal, s), exp_n);
        assert_eq!(super::row_height_px(Density::Compact, s), exp_c);
    }
    assert!(super::toolbar_dip(Density::Compact) < super::toolbar_dip(Density::Normal));
    assert!(super::toolbar_pad_dip(Density::Compact) < super::toolbar_pad_dip(Density::Normal));
    let (np, ns, nd) = super::sidebar_dips(Density::Normal);
    let (cp, cs, cd) = super::sidebar_dips(Density::Compact);
    assert!(cp < np && cs < ns && cd < nd);
    let g_norm = crate::grid::GridGeom::new(1000.0, 1.25, 160);
    display::set(Display {
        density: Density::Compact,
        ..Default::default()
    });
    let g_comp = crate::grid::GridGeom::new(1000.0, 1.25, 160);
    display::set(Display::default());
    assert_eq!(g_norm, g_comp);
}

#[test]
fn preserved_scroll_anchors_visible_focus_or_top_row() {
    let off = super::preserved_scroll_offset(160.0, 32.0, 26.0, 400.0, Some(10));
    assert_eq!(off, 100.0, "row 10 stays at y=160px on screen");
    assert_eq!(
        super::preserved_scroll_offset(off, 26.0, 32.0, 400.0, Some(10)),
        160.0
    );
    assert_eq!(
        super::preserved_scroll_offset(0.0, 32.0, 26.0, 400.0, Some(2)),
        0.0
    );
    assert_eq!(
        super::preserved_scroll_offset(0.0, 32.0, 26.0, 400.0, Some(50)),
        0.0
    );
    assert_eq!(
        super::preserved_scroll_offset(320.0, 32.0, 26.0, 400.0, None),
        260.0
    );
}
