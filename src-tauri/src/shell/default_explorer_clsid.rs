use crate::error::AppError;
use crate::shell::default_explorer::is_luna_command;
use crate::shell::default_explorer_reg::{
    command_subkey_for, create_key_write_hkcu, read_string_value_hkcu, write_reg_sz, RegTarget,
};
use std::path::Path;

/// Shell namespace CLSID opened by Win+E and the Windows Explorer taskbar icon (Home).
pub const WIN_E_HOME_CLSID: &str = "{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
/// Native Shell CLSID for This PC (`explorer.exe ::{20D04FE0-3AEA-1069-A2D8-08002B30309D}`).
pub const THIS_PC_CLSID: &str = "{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
/// Relative `HKCU\Software\Classes` subkey for the Win+E Home namespace class.
pub(crate) const WIN_E_CLASS_SUBKEY: &str = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
/// Verb invoked by Windows Shell when launching Home via Win+E.
pub(crate) const WIN_E_VERB: &str = "opennewwindow";
/// Registry backup subkey name under `Software\LunaExplorer\DefaultExplorerBackup`.
pub(crate) const WIN_E_BACKUP_NAME: &str = r"CLSID_{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";

/// Shared backup/restore descriptor for the Win+E Home CLSID key.
pub(crate) const WIN_E_REG_TARGET: RegTarget<'static> = RegTarget {
    class_subkey: WIN_E_CLASS_SUBKEY,
    verb: WIN_E_VERB,
    backup_name: WIN_E_BACKUP_NAME,
};

/// Formats the Win+E Home `opennewwindow\command` command line for `exe_path`.
pub fn format_home_command(exe_path: &Path) -> String {
    let raw = exe_path.to_string_lossy();
    let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    format!("\"{clean}\" --home")
}

/// Writes `HKCU\...\CLSID\{52205fd8-...}\shell\opennewwindow\command` with `--home` and empty `DelegateExecute`.
pub(crate) fn write_win_e_handler(classes_base: &str, exe_path: &Path) -> Result<(), AppError> {
    let cmd_key = command_subkey_for(classes_base, WIN_E_CLASS_SUBKEY, WIN_E_VERB);
    let guard = create_key_write_hkcu(&cmd_key)?;
    let cmd = format_home_command(exe_path);
    write_reg_sz(guard.0, None, &cmd, &cmd_key)?;
    // Empty `DelegateExecute` overrides Explorer's HKLM Home COM delegate so `(Default)` launches Luna.
    write_reg_sz(guard.0, Some("DelegateExecute"), "", &cmd_key)
}

/// Returns `(matches_current_exe, points_to_any_luna, raw_command, delegate_execute)` for the Win+E CLSID key.
pub(crate) fn inspect_win_e_details(
    classes_base: &str,
    exe_path: &Path,
) -> (bool, bool, Option<String>, Option<String>) {
    let cmd_key = command_subkey_for(classes_base, WIN_E_CLASS_SUBKEY, WIN_E_VERB);
    let cmd = read_string_value_hkcu(&cmd_key, None);
    let delegate = read_string_value_hkcu(&cmd_key, Some("DelegateExecute"));
    let expected = format_home_command(exe_path);
    let matches_current = cmd
        .as_deref()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case(&expected))
        && delegate.as_deref() == Some("");
    let has_luna = cmd.as_deref().is_some_and(is_luna_command);
    (matches_current, has_luna, cmd, delegate)
}

#[cfg(test)]
mod tests {
    use super::{
        format_home_command, WIN_E_BACKUP_NAME, WIN_E_CLASS_SUBKEY, WIN_E_HOME_CLSID, WIN_E_VERB,
    };
    use crate::shell::default_explorer::{
        cleanup_default_explorer_under, get_status_under, is_default_explorer_under,
        set_default_explorer_under, sync_moved_exe_under,
    };
    use crate::shell::default_explorer_reg::{
        command_subkey_for, create_key_write_hkcu, key_exists_hkcu, open_key_read_hkcu,
        read_raw_value, read_string_value_hkcu, write_reg_sz, HkcuTestTreeGuard,
    };
    use std::path::Path;

    fn clsid_test_paths(tag: &str) -> (HkcuTestTreeGuard, String, String) {
        let root = format!(r"Software\LunaExplorerTest_{}_{}", std::process::id(), tag);
        let classes = format!(r"{root}\Classes");
        let backup = format!(r"{root}\Backup");
        (HkcuTestTreeGuard(root), classes, backup)
    }

    #[test]
    fn writes_win_e_clsid_with_home_flag_and_empty_delegate_and_cleans_up() {
        let (_guard, classes, backup) = clsid_test_paths("win_e_clsid");
        let sibling_clsid = format!(r"{classes}\CLSID\{{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}}");
        let _sib = create_key_write_hkcu(&sibling_clsid).expect("seed sibling clsid");
        let exe = Path::new(r"C:\LunaTest\luna-explorer.exe");

        let st = set_default_explorer_under(&classes, &backup, exe, true, false).expect("enable");
        assert!(st.enabled);
        assert!(is_default_explorer_under(&classes, exe));

        let cmd_key = command_subkey_for(&classes, WIN_E_CLASS_SUBKEY, WIN_E_VERB);
        assert_eq!(
            read_string_value_hkcu(&cmd_key, None),
            Some(format_home_command(exe))
        );
        assert_eq!(
            read_string_value_hkcu(&cmd_key, Some("DelegateExecute")).as_deref(),
            Some("")
        );
        assert!(key_exists_hkcu(&format!(r"{backup}\{WIN_E_BACKUP_NAME}")));

        cleanup_default_explorer_under(&classes, &backup).expect("cleanup");
        assert!(!key_exists_hkcu(&format!(
            r"{classes}\CLSID\{WIN_E_HOME_CLSID}"
        )));
        assert!(key_exists_hkcu(&sibling_clsid));
    }

    #[test]
    fn backs_up_and_restores_preexisting_win_e_clsid_and_syncs_moved_exe() {
        let (_guard, classes, backup) = clsid_test_paths("win_e_restore");
        let cmd_key = command_subkey_for(&classes, WIN_E_CLASS_SUBKEY, WIN_E_VERB);
        {
            let h = create_key_write_hkcu(&cmd_key).expect("seed pre-existing clsid handler");
            write_reg_sz(h.0, None, r#"C:\Other\files.exe --home"#, &cmd_key).expect("seed cmd");
            write_reg_sz(h.0, Some("DelegateExecute"), "{99999999}", &cmd_key).expect("seed del");
        }

        let v1 = Path::new(r"C:\Old\luna-explorer.exe");
        let v2 = Path::new(r"D:\New\luna-explorer.exe");
        set_default_explorer_under(&classes, &backup, v1, true, false).expect("enable v1");
        assert!(!is_default_explorer_under(&classes, v2));
        assert!(sync_moved_exe_under(&classes, &backup, v2, false).expect("sync v2"));
        assert!(is_default_explorer_under(&classes, v2));
        assert_eq!(
            read_string_value_hkcu(&cmd_key, None),
            Some(format_home_command(v2))
        );

        set_default_explorer_under(&classes, &backup, v2, false, false).expect("disable");
        assert_eq!(
            read_string_value_hkcu(&cmd_key, None).as_deref(),
            Some(r#"C:\Other\files.exe --home"#)
        );
        let restored = open_key_read_hkcu(&cmd_key).expect("restored clsid key");
        assert!(read_raw_value(restored.0, Some("DelegateExecute")).is_some());
        assert_eq!(
            read_string_value_hkcu(&cmd_key, Some("DelegateExecute")).as_deref(),
            Some("{99999999}")
        );
    }

    #[test]
    fn is_default_explorer_requires_all_three_keys() {
        let (_guard, classes, backup) = clsid_test_paths("all_three");
        let exe = Path::new(r"C:\LunaTest\luna-explorer.exe");
        set_default_explorer_under(&classes, &backup, exe, true, false).expect("enable");
        assert!(is_default_explorer_under(&classes, exe));

        // Break CLSID DelegateExecute: must no longer report enabled.
        let clsid_cmd = command_subkey_for(&classes, WIN_E_CLASS_SUBKEY, WIN_E_VERB);
        {
            let h = create_key_write_hkcu(&clsid_cmd).expect("open clsid cmd");
            write_reg_sz(h.0, Some("DelegateExecute"), "{blocked}", &clsid_cmd).expect("corrupt");
        }
        assert!(!is_default_explorer_under(&classes, exe));
        assert!(!get_status_under(&classes, exe, false).enabled);

        // Repair CLSID, then break Directory: must still return false.
        {
            let h = create_key_write_hkcu(&clsid_cmd).expect("repair clsid cmd");
            write_reg_sz(h.0, Some("DelegateExecute"), "", &clsid_cmd).expect("repair");
        }
        let dir_cmd = command_subkey_for(&classes, "Directory", "open");
        {
            let h = create_key_write_hkcu(&dir_cmd).expect("corrupt dir");
            write_reg_sz(h.0, None, r#"C:\Other\alt.exe "%1""#, &dir_cmd).expect("override");
        }
        assert!(!is_default_explorer_under(&classes, exe));
    }
}
