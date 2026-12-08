use super::{
    caption_hit, caption_rects, ensure_tab_visible, hit, layout, layout_scrolled, CaptionButton,
    TabHit,
};

#[test]
fn lays_out_and_hits_tabs_close_plus_and_caption() {
    let strip = layout(3, 1200.0, 1.0);
    assert_eq!(strip.tabs.len(), 3);
    assert!(strip.sidebar_toggle.1 < strip.tabs[0].0);
    assert_eq!(
        hit(&strip, strip.sidebar_toggle.0 + 4.0, 1.0),
        Some(TabHit::SidebarToggle)
    );
    assert!(
        (strip.tabs[0].1 - strip.tabs[0].0 - 230.0).abs() < 0.01,
        "clamped to max width"
    );
    assert!(strip.plus.0 > strip.tabs[2].1);
    assert_eq!(
        hit(&strip, strip.tabs[1].0 + 20.0, 1.0),
        Some(TabHit::Tab(1))
    );
    assert_eq!(
        hit(&strip, strip.tabs[1].1 - 15.0, 1.0),
        Some(TabHit::Close(1))
    );
    assert_eq!(hit(&strip, strip.plus.0 + 5.0, 1.0), Some(TabHit::New));
    assert_eq!(hit(&strip, 1000.0, 1.0), None);
    assert_eq!(caption_hit(1200.0, 1000.0, 1.0), None);
    assert_eq!(caption_hit(1200.0, 1070.0, 1.0), Some(CaptionButton::Min));
    assert_eq!(caption_hit(1200.0, 1120.0, 1.0), Some(CaptionButton::Max));
    assert_eq!(caption_hit(1200.0, 1180.0, 1.0), Some(CaptionButton::Close));

    let narrow = layout(20, 800.0, 1.0);
    let min_cap_x = caption_rects(800.0, 1.0)[0].1;
    assert!(
        narrow.plus.1 <= min_cap_x + 0.01,
        "tabs and + never overlap caption buttons"
    );
}

#[test]
fn overflow_scroll_buttons_and_ensure_active_visible() {
    let s0 = layout_scrolled(20, 800.0, 1.0, 0.0);
    assert!(s0.max_scroll > 0.0);
    let l = s0.scroll_left.expect("left arrow when overflowing");
    let r = s0.scroll_right.expect("right arrow when overflowing");
    assert!(s0.sidebar_toggle.1 < l.0);
    assert_eq!(hit(&s0, l.0 + 2.0, 1.0), Some(TabHit::ScrollLeft));
    assert_eq!(hit(&s0, r.0 + 2.0, 1.0), Some(TabHit::ScrollRight));
    let sc = ensure_tab_visible(20, 19, 800.0, 1.0, 0.0);
    assert!(sc > 0.0);
    let s_end = layout_scrolled(20, 800.0, 1.0, sc);
    assert!(s_end.tabs[19].0 >= s_end.view_x0 - 0.1 && s_end.tabs[19].1 <= s_end.view_x1 + 0.1);
}
