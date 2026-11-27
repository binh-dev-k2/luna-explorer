use luna_explorer_lib::error::AppError;
use luna_explorer_lib::fs::list::{filetime_to_unix_ms, normalize_extended_path};
use windows::Win32::Foundation::FILETIME;

#[test]
fn normalizes_standard_drive_and_unc_paths() {
    assert_eq!(normalize_extended_path("C:").expect("c:"), r"\\?\C:\");
    assert_eq!(normalize_extended_path(r"c:\").expect("c:\\"), r"\\?\C:\");
    assert_eq!(
        normalize_extended_path("C:/Windows/System32/").expect("sys32"),
        r"\\?\C:\Windows\System32"
    );
    assert_eq!(
        normalize_extended_path(r"C:\Windows\..\Users\.\Test").expect("dots"),
        r"\\?\C:\Users\Test"
    );
    assert_eq!(
        normalize_extended_path(r"\\server\share\docs\").expect("unc"),
        r"\\?\UNC\server\share\docs"
    );
    assert_eq!(
        normalize_extended_path(r"\\?\C:\already\extended\").expect("ext"),
        r"\\?\C:\already\extended"
    );
}

#[test]
fn rejects_empty_and_null_paths() {
    assert!(matches!(
        normalize_extended_path("   "),
        Err(AppError::InvalidPath(_))
    ));
    assert!(matches!(
        normalize_extended_path("C:\\a\0b"),
        Err(AppError::InvalidPath(_))
    ));
}

#[test]
fn converts_filetime_accurately() {
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    assert_eq!(filetime_to_unix_ms(zero), 0);

    let ticks: u64 = 116_444_736_010_000_000;
    let one_sec = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    assert_eq!(filetime_to_unix_ms(one_sec), 1_000);
}
