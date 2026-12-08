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
    let (sma, smb) = super::super_menu_x(1.0);
    assert_eq!(
        hit_test((sma + smb) / 2.0, 20.0, 1200.0, 1.0, &[]),
        Hit::SuperMenu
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
    for (s, exp_c, exp_n, exp_s) in [
        (1.0, 26.0, 32.0, 40.0),
        (1.25, 33.0, 40.0, 50.0),
        (1.5, 39.0, 48.0, 60.0),
        (2.0, 52.0, 64.0, 80.0),
    ] {
        assert_eq!(super::row_height_px(Density::Compact, s), exp_c);
        assert_eq!(super::row_height_px(Density::Normal, s), exp_n);
        assert_eq!(super::row_height_px(Density::Spacious, s), exp_s);
    }
    assert!(super::toolbar_dip(Density::Compact) < super::toolbar_dip(Density::Normal));
    assert!(super::toolbar_dip(Density::Normal) < super::toolbar_dip(Density::Spacious));
    assert!(super::toolbar_pad_dip(Density::Compact) < super::toolbar_pad_dip(Density::Normal));
    assert!(super::toolbar_pad_dip(Density::Normal) < super::toolbar_pad_dip(Density::Spacious));
    let (cp, cs, cd) = super::sidebar_dips(Density::Compact);
    let (np, ns, nd) = super::sidebar_dips(Density::Normal);
    let (sp, ss, sd) = super::sidebar_dips(Density::Spacious);
    assert!(cp < np && cs < ns && cd < nd);
    assert!(np < sp && ns < ss && nd < sd);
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

#[test]
fn top_vs_bottom_toolbar_preserves_list_height_and_orders_bands() {
    let top = super::chrome_vertical_bands(800, 38, 48, 66, 26, false);
    assert_eq!(top, (86, 38, 774, 622));
    let bot = super::chrome_vertical_bands(800, 38, 48, 66, 26, true);
    assert_eq!(bot, (38, 752, 726, 622));
    assert_eq!(
        hit_test(600.0, 772.0 - bot.1 as f32, 1200.0, 1.0, &[(250.0, 320.0)]),
        Hit::Address
    );
}
