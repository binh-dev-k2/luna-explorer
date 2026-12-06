//! Making Luna the default file manager for this user only (HKCU, reversible): folders and
//! drives open in Luna, and Win+E opens Luna's Home. Special shell folders (Recycle Bin,
//! Control Panel) keep opening in Explorer.

use crate::winreg;
use crate::CoreError;

/// Explorer's "This PC / Home" object, whose `opennewwindow` verb Win+E runs.
const WIN_E_CLSID: &str = "{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
const VERB: &str = "luna";

fn classes(base: &str, rest: &str) -> String {
    format!(r"{base}\{rest}")
}

/// Points folders, drives and Win+E at `exe`. `base` is `Software\Classes` in real use.
pub fn enable(base: &str, exe: &str) -> Result<(), CoreError> {
    let open = format!("\"{exe}\" \"%1\"");
    for class in ["Directory", "Drive"] {
        let shell = classes(base, &format!(r"{class}\shell"));
        winreg::set_str(&format!(r"{shell}\{VERB}"), None, "Open in Luna")?;
        winreg::set_str(&format!(r"{shell}\{VERB}\command"), None, &open)?;
        winreg::set_str(&shell, None, VERB)?;
    }
    let win_e = classes(
        base,
        &format!(r"CLSID\{WIN_E_CLSID}\shell\opennewwindow\command"),
    );
    winreg::set_str(&win_e, None, &format!("\"{exe}\""))?;
    // An empty DelegateExecute makes Explorer run the command instead of its own handler.
    winreg::set_str(&win_e, Some("DelegateExecute"), "")?;
    notify();
    Ok(())
}

/// Undoes [`enable`]: restores Windows Explorer by removing all Luna HKCU verbs and Win+E CLSID.
pub fn disable(base: &str) -> Result<(), CoreError> {
    for class in ["Directory", r"Directory\Background", "Drive", "Folder"] {
        let shell = classes(base, &format!(r"{class}\shell"));
        winreg::delete_tree(&format!(r"{shell}\{VERB}"))?;
        if winreg::get_str(&shell, None).as_deref() == Some(VERB) {
            winreg::delete_value(&shell, None)?;
        }
    }
    winreg::delete_tree(&classes(base, &format!(r"CLSID\{WIN_E_CLSID}")))?;
    notify();
    Ok(())
}

/// `true` when folders currently open in `exe`.
pub fn is_enabled(base: &str, exe: &str) -> bool {
    let cmd = winreg::get_str(
        &classes(base, &format!(r"Directory\shell\{VERB}\command")),
        None,
    );
    let default = winreg::get_str(&classes(base, r"Directory\shell"), None);
    default.as_deref() == Some(VERB)
        && cmd.is_some_and(|c| c.to_lowercase().contains(&exe.to_lowercase()))
}

/// Tells Explorer that file associations changed.
fn notify() {
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    // SAFETY: A notification without item pointers.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

#[cfg(test)]
mod tests {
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
        winreg::set_str(&format!(r"{base}\Folder\shell\{VERB}\command"), None, exe).unwrap();
        disable(base).unwrap();
        assert!(!is_enabled(base, exe));
        assert_eq!(
            winreg::get_str(&format!(r"{base}\Folder\shell\{VERB}\command"), None),
            None
        );
        assert_eq!(
            winreg::get_str(&format!(r"{base}\Directory\shell"), None),
            None
        );
        winreg::delete_tree(r"Software\LunaTest\fm").unwrap();
        winreg::prune_empty_test_root();
    }
}
