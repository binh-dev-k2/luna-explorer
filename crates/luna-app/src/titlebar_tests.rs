use super::{clamp_maximized_rect, hit_test_client, resize_edge};
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{
    HTCAPTION, HTCLIENT, HTCLOSE, HTMAXBUTTON, HTMINBUTTON, HTTOP, HTTOPLEFT, HTTOPRIGHT,
};

#[test]
fn maximized_rect_insets_only_autohide_edges_touching_monitor() {
    let mon = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    let normal_work = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1032,
    };
    assert_eq!(
        clamp_maximized_rect(normal_work, mon, [false, false, false, true]),
        normal_work
    );
    let clamped = clamp_maximized_rect(mon, mon, [false, false, false, true]);
    assert_eq!(clamped.bottom, 1078);
    assert_eq!((clamped.left, clamped.top, clamped.right), (0, 0, 1920));
}

#[test]
fn hittest_distinguishes_resize_caption_tabs_and_buttons() {
    assert_eq!(
        hit_test_client(5.0, 1.0, 1200.0, 38.0, 1.0, false, false, 1),
        Some(HTTOPLEFT as isize)
    );
    assert_eq!(
        hit_test_client(600.0, 2.0, 1200.0, 38.0, 1.0, false, false, 1),
        Some(HTTOP as isize)
    );
    assert_eq!(
        hit_test_client(1195.0, 1.0, 1200.0, 38.0, 1.0, false, false, 1),
        Some(HTTOPRIGHT as isize)
    );
    assert_eq!(
        hit_test_client(1195.0, 1.0, 1200.0, 38.0, 1.0, true, false, 1),
        Some(HTCLOSE as isize)
    );
    assert_eq!(
        hit_test_client(1130.0, 18.0, 1200.0, 38.0, 1.0, false, false, 1),
        Some(HTMAXBUTTON as isize)
    );
    assert_eq!(
        hit_test_client(1080.0, 18.0, 1200.0, 38.0, 1.0, false, false, 1),
        Some(HTMINBUTTON as isize)
    );
    assert_eq!(
        hit_test_client(900.0, 18.0, 1200.0, 38.0, 1.0, false, false, 1),
        Some(HTCAPTION as isize)
    );
    assert_eq!(
        hit_test_client(20.0, 18.0, 1200.0, 38.0, 1.0, false, false, 1),
        Some(HTCLIENT as isize)
    );
    assert_eq!(
        hit_test_client(60.0, 18.0, 1200.0, 38.0, 1.0, false, false, 1),
        Some(HTCLIENT as isize)
    );
    assert_eq!(
        hit_test_client(900.0, 50.0, 1200.0, 38.0, 1.0, false, false, 1),
        Some(HTCLIENT as isize)
    );
}

#[test]
fn resize_edges_inside_the_client_area() {
    use windows::Win32::UI::WindowsAndMessaging::{
        HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT,
    };
    let (w, h) = (1000.0, 700.0);
    assert_eq!(resize_edge(2.0, 300.0, w, h, 1.0), Some(HTLEFT));
    assert_eq!(resize_edge(997.0, 300.0, w, h, 1.0), Some(HTRIGHT));
    assert_eq!(resize_edge(500.0, 698.0, w, h, 1.0), Some(HTBOTTOM));
    assert_eq!(resize_edge(2.0, 698.0, w, h, 1.0), Some(HTBOTTOMLEFT));
    assert_eq!(resize_edge(8.0, 698.0, w, h, 1.0), Some(HTBOTTOMLEFT));
    assert_eq!(resize_edge(997.0, 692.0, w, h, 1.0), Some(HTBOTTOMRIGHT));
    assert_eq!(resize_edge(500.0, 300.0, w, h, 1.0), None);
    assert_eq!(
        resize_edge(2.0, 1.0, w, h, 1.0),
        None,
        "top edge belongs to hit_test_client"
    );
}
