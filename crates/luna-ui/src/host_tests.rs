use super::mouse_point;
use windows::Win32::Foundation::LPARAM;

#[test]
fn decodes_signed_mouse_coordinates() {
    assert_eq!(mouse_point(LPARAM(0x0020_0010)), (16.0, 32.0));
    assert_eq!(mouse_point(LPARAM(0xFFFF_FFFE)), (-2.0, -1.0));
}
