use super::*;

#[test]
fn enable_and_disable_round_trip_under_a_test_key() {
    let base = r"Software\LunaTest\fm\Classes";
    winreg::delete_tree(r"Software\LunaTest\fm").unwrap();
    let exe = r"C:\Apps\Luna\luna.exe";
    assert!(!is_enabled(base, exe));
    enable(base, exe).unwrap();
    assert!(is_enabled(base, exe));
    assert_eq!(
        winreg::get_str(&format!(r"{base}\Drive\shell\luna\command"), None).as_deref(),
        Some(r#""C:\Apps\Luna\luna.exe" "%1""#)
    );
    assert_eq!(
        winreg::get_str(&format!(r"{base}\Folder\shell"), None),
        None,
        "Folder virtual class must not be claimed"
    );
    assert_eq!(
        winreg::get_str(
            &format!(r"{base}\CLSID\{WIN_E_CLSID}\shell\opennewwindow\command"),
            Some("DelegateExecute")
        )
        .as_deref(),
        Some("")
    );
    assert!(
        !is_enabled(base, r"D:\other\luna.exe"),
        "another copy is not 'enabled'"
    );
    disable(base, Some(exe)).unwrap();
    assert!(!is_enabled(base, exe));
    assert_eq!(
        winreg::get_str(&format!(r"{base}\Directory\shell"), None),
        None
    );
    winreg::delete_tree(r"Software\LunaTest\fm").unwrap();
    winreg::prune_empty_test_root();
}

#[test]
fn preserves_other_app_directory_open_and_explore_commands() {
    let base = r"Software\LunaTest\fm_other\Classes";
    winreg::delete_tree(r"Software\LunaTest\fm_other").unwrap();
    let other_cmd = r#""C:\OtherFM\other.exe" "%1""#;
    winreg::set_str(
        &format!(r"{base}\Directory\shell\open\command"),
        None,
        other_cmd,
    )
    .unwrap();
    winreg::set_str(
        &format!(r"{base}\Directory\shell\explore\command"),
        None,
        other_cmd,
    )
    .unwrap();
    winreg::set_str(
        &format!(r"{base}\Folder\shell\open\command"),
        None,
        other_cmd,
    )
    .unwrap();

    let exe = r"C:\Apps\Luna\luna.exe";
    enable(base, exe).unwrap();
    assert_eq!(
        winreg::get_str(&format!(r"{base}\Directory\shell\open\command"), None).as_deref(),
        Some(other_cmd)
    );
    clear_intercept(base, Some(exe)).unwrap();
    disable(base, Some(exe)).unwrap();
    assert_eq!(
        winreg::get_str(&format!(r"{base}\Directory\shell\open\command"), None).as_deref(),
        Some(other_cmd)
    );
    assert_eq!(
        winreg::get_str(&format!(r"{base}\Directory\shell\explore\command"), None).as_deref(),
        Some(other_cmd)
    );
    assert_eq!(
        winreg::get_str(&format!(r"{base}\Folder\shell\open\command"), None).as_deref(),
        Some(other_cmd)
    );
    winreg::delete_tree(r"Software\LunaTest\fm_other").unwrap();
    winreg::prune_empty_test_root();
}

#[test]
fn extended_options_write_and_clean_luna_owned_keys() {
    let base = r"Software\LunaTest\fm_ext\Classes";
    winreg::delete_tree(r"Software\LunaTest\fm_ext").unwrap();
    let exe = r"C:\Apps\Luna\luna.exe";
    enable_with_options(
        base,
        exe,
        DefaultFmOptions {
            intercept_show_in_folder: true,
        },
    )
    .unwrap();
    assert_eq!(
        winreg::get_str(&format!(r"{base}\Directory\Background\shell"), None),
        None
    );
    assert_eq!(
        winreg::get_str(&format!(r"{base}\Folder\shell"), None),
        None
    );
    assert_eq!(
        winreg::get_str(
            &format!(r"{base}\Directory\shell\explore\command"),
            Some("DelegateExecute")
        )
        .as_deref(),
        Some("")
    );
    // Clearing with another exe must NOT delete keys owned by `exe`.
    clear_intercept(base, Some(r"D:\Wrong\luna.exe")).unwrap();
    assert!(winreg::get_str(&format!(r"{base}\Directory\shell\open\command"), None).is_some());

    clear_intercept(base, Some(exe)).unwrap();
    assert_eq!(
        winreg::get_str(&format!(r"{base}\Directory\shell\explore\command"), None),
        None
    );
    disable(base, Some(exe)).unwrap();
    winreg::delete_tree(r"Software\LunaTest\fm_ext").unwrap();
    winreg::prune_empty_test_root();
}

#[test]
fn intercept_never_overwrites_another_apps_open_command() {
    let base = r"Software\LunaTest\fm_conflict\Classes";
    winreg::delete_tree(r"Software\LunaTest\fm_conflict").unwrap();
    let exe = r"C:\Apps\Luna\luna.exe";
    let other = r#""C:\Apps\Other\other.exe" "%1""#;
    let open_cmd = format!(r"{base}\Directory\shell\open\command");
    winreg::set_str(&open_cmd, None, other).unwrap();

    assert!(intercept_conflict(base, exe).is_some());
    let on = DefaultFmOptions {
        intercept_show_in_folder: true,
    };
    assert!(enable_with_options(base, exe, on).is_err());
    assert_eq!(winreg::get_str(&open_cmd, None).as_deref(), Some(other));
    assert!(!is_enabled(base, exe), "nothing is written when refusing");

    enable_with_options(base, exe, DefaultFmOptions::default()).unwrap();
    disable(base, Some(exe)).unwrap();
    assert_eq!(winreg::get_str(&open_cmd, None).as_deref(), Some(other));

    winreg::delete_tree(r"Software\LunaTest\fm_conflict").unwrap();
    winreg::prune_empty_test_root();
}
