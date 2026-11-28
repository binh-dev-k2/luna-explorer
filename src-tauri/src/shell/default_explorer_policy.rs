use crate::error::AppError;
use crate::fs::list::to_wide_z;
use crate::shell::default_explorer::{
    cleanup_default_explorer_under, is_default_explorer_under, is_luna_command,
    set_default_explorer_under, sync_moved_exe_under,
};
use crate::shell::default_explorer_clsid::{WIN_E_CLASS_SUBKEY, WIN_E_VERB};
use crate::shell::default_explorer_reg::{
    command_subkey_for, read_raw_value, read_string_value_hkcu, RegKeyGuard,
};
use crate::shell::default_explorer_status::{
    build_status_under, DefaultExplorerPolicy, DefaultExplorerStatus,
};
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY,
    REG_DWORD,
};

/// Registry subkey under `HKLM` containing enterprise policy for Luna Explorer.
pub const POLICY_SUBKEY: &str = r"Software\Policies\LunaExplorer";
/// REG_DWORD value name controlling default-explorer behavior (`1` force enable, `0` forbid).
pub const POLICY_VALUE_NAME: &str = "DefaultExplorer";

fn open_key_read_root(root: HKEY, subkey: &str) -> Option<RegKeyGuard> {
    let wide = to_wide_z(subkey);
    let mut raw_key = HKEY::default();
    // SAFETY: Opens an existing registry subkey under `root` (`HKLM` or test `HKCU`) with read-only 64-bit view access.
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(wide.as_ptr()),
            Some(0),
            KEY_READ | KEY_WOW64_64KEY,
            &raw mut raw_key,
        )
    };
    (status == ERROR_SUCCESS).then_some(RegKeyGuard(raw_key))
}

/// Reads a `REG_DWORD` value under `root\subkey\name`, returning `None` when absent or non-DWORD.
pub(crate) fn read_dword_value(root: HKEY, subkey: &str, name: &str) -> Option<u32> {
    let guard = open_key_read_root(root, subkey)?;
    let snap = read_raw_value(guard.0, Some(name))?;
    if snap.reg_type != REG_DWORD.0 || snap.data.len() != 4 {
        return None;
    }
    Some(u32::from_le_bytes([
        snap.data[0],
        snap.data[1],
        snap.data[2],
        snap.data[3],
    ]))
}

/// Reads `DefaultExplorer` DWORD policy from `root\subkey` without modifying any key.
pub fn read_policy_from(root: HKEY, subkey: &str) -> DefaultExplorerPolicy {
    match read_dword_value(root, subkey, POLICY_VALUE_NAME) {
        Some(1) => DefaultExplorerPolicy::ForceEnabled,
        Some(0) => DefaultExplorerPolicy::ForceDisabled,
        _ => DefaultExplorerPolicy::UserChoice,
    }
}

/// Test helper: reads policy from a temporary key inside `HKCU` (never touches `HKLM`).
pub fn read_policy_under_hkcu(subkey: &str) -> DefaultExplorerPolicy {
    read_policy_from(HKEY_CURRENT_USER, subkey)
}

/// Reads machine-wide enterprise policy from `HKLM\Software\Policies\LunaExplorer` (read-only).
pub fn read_machine_policy() -> DefaultExplorerPolicy {
    read_policy_from(HKEY_LOCAL_MACHINE, POLICY_SUBKEY)
}

fn has_any_luna_handler(classes_base: &str) -> bool {
    let dir_cmd =
        read_string_value_hkcu(&command_subkey_for(classes_base, "Directory", "open"), None);
    let drv_cmd = read_string_value_hkcu(&command_subkey_for(classes_base, "Drive", "open"), None);
    let clsid_cmd = read_string_value_hkcu(
        &command_subkey_for(classes_base, WIN_E_CLASS_SUBKEY, WIN_E_VERB),
        None,
    );
    [dir_cmd, drv_cmd, clsid_cmd]
        .iter()
        .any(|opt| opt.as_deref().is_some_and(is_luna_command))
}

/// Enforces `policy` at startup for the current user's `HKCU` handlers without ever writing `HKLM`.
pub fn apply_startup_policy_under(
    classes_base: &str,
    backup_base: &str,
    exe_path: &Path,
    is_debug: bool,
    policy: DefaultExplorerPolicy,
) -> Result<bool, AppError> {
    match policy {
        DefaultExplorerPolicy::ForceDisabled => {
            if has_any_luna_handler(classes_base) {
                cleanup_default_explorer_under(classes_base, backup_base)?;
                return Ok(true);
            }
            Ok(false)
        }
        DefaultExplorerPolicy::ForceEnabled => {
            if is_debug || is_default_explorer_under(classes_base, exe_path) {
                return Ok(false);
            }
            set_default_explorer_under(classes_base, backup_base, exe_path, true, false)?;
            Ok(true)
        }
        DefaultExplorerPolicy::UserChoice => {
            sync_moved_exe_under(classes_base, backup_base, exe_path, is_debug)
        }
    }
}

/// Applies a user toggle request under `HKCU` while strictly enforcing administrator `policy`.
pub fn set_default_explorer_with_policy_under(
    classes_base: &str,
    backup_base: &str,
    exe_path: &Path,
    enabled: bool,
    is_debug: bool,
    policy: DefaultExplorerPolicy,
) -> Result<DefaultExplorerStatus, AppError> {
    match policy {
        DefaultExplorerPolicy::ForceDisabled if enabled => {
            return Err(AppError::Unsupported(
                "Chính sách hệ thống đang khóa không cho đặt Luna làm Explorer mặc định.".into(),
            ));
        }
        DefaultExplorerPolicy::ForceEnabled if !enabled => {
            return Err(AppError::Unsupported(
                "Chính sách hệ thống đang bắt buộc giữ Luna làm Explorer mặc định.".into(),
            ));
        }
        _ => {}
    }
    set_default_explorer_under(classes_base, backup_base, exe_path, enabled, is_debug)?;
    Ok(build_status_under(classes_base, exe_path, is_debug, policy))
}

#[cfg(test)]
mod tests {
    use super::{
        apply_startup_policy_under, read_policy_under_hkcu, set_default_explorer_with_policy_under,
        POLICY_VALUE_NAME,
    };
    use crate::error::AppError;
    use crate::shell::default_explorer::{
        get_status_under, is_default_explorer_under, set_default_explorer_under,
    };
    use crate::shell::default_explorer_reg::{
        command_subkey_for, create_key_write_hkcu, key_exists_hkcu, read_string_value_hkcu,
        write_raw_value, write_reg_sz, HkcuTestTreeGuard,
    };
    use crate::shell::default_explorer_status::DefaultExplorerPolicy;
    use std::path::Path;
    use windows::Win32::System::Registry::REG_DWORD;

    fn policy_test_paths(tag: &str) -> (HkcuTestTreeGuard, String, String, String) {
        let root = format!(r"Software\LunaExplorerTest_{}_{}", std::process::id(), tag);
        let classes = format!(r"{root}\Classes");
        let backup = format!(r"{root}\Backup");
        let policy_key = format!(r"{root}\Policies\LunaExplorer");
        (HkcuTestTreeGuard(root), classes, backup, policy_key)
    }

    #[test]
    fn reads_policy_dword_values_under_hkcu_test_key() {
        let (_guard, _classes, _backup, policy_key) = policy_test_paths("policy_read");
        assert_eq!(
            read_policy_under_hkcu(&policy_key),
            DefaultExplorerPolicy::UserChoice
        );

        let guard = create_key_write_hkcu(&policy_key).expect("create test policy key");
        write_raw_value(
            guard.0,
            Some(POLICY_VALUE_NAME),
            REG_DWORD.0,
            &1u32.to_le_bytes(),
            &policy_key,
        )
        .expect("write dword 1");
        assert_eq!(
            read_policy_under_hkcu(&policy_key),
            DefaultExplorerPolicy::ForceEnabled
        );

        write_raw_value(
            guard.0,
            Some(POLICY_VALUE_NAME),
            REG_DWORD.0,
            &0u32.to_le_bytes(),
            &policy_key,
        )
        .expect("write dword 0");
        assert_eq!(
            read_policy_under_hkcu(&policy_key),
            DefaultExplorerPolicy::ForceDisabled
        );

        write_raw_value(
            guard.0,
            Some(POLICY_VALUE_NAME),
            REG_DWORD.0,
            &2u32.to_le_bytes(),
            &policy_key,
        )
        .expect("write dword 2");
        assert_eq!(
            read_policy_under_hkcu(&policy_key),
            DefaultExplorerPolicy::UserChoice
        );

        write_reg_sz(guard.0, Some(POLICY_VALUE_NAME), "1", &policy_key).expect("write reg_sz");
        assert_eq!(
            read_policy_under_hkcu(&policy_key),
            DefaultExplorerPolicy::UserChoice
        );
    }

    #[test]
    fn startup_policy_force_enabled_auto_enables_for_user() {
        let (_guard, classes, backup, _policy_key) = policy_test_paths("policy_force_on");
        let exe = Path::new(r"C:\Program Files\Luna Explorer\luna-explorer.exe");

        assert!(!apply_startup_policy_under(
            &classes,
            &backup,
            exe,
            true,
            DefaultExplorerPolicy::ForceEnabled
        )
        .expect("debug skipped"));
        assert!(apply_startup_policy_under(
            &classes,
            &backup,
            exe,
            false,
            DefaultExplorerPolicy::ForceEnabled
        )
        .expect("auto enable"));
        assert!(is_default_explorer_under(&classes, exe));
        assert!(!apply_startup_policy_under(
            &classes,
            &backup,
            exe,
            false,
            DefaultExplorerPolicy::ForceEnabled
        )
        .expect("idempotent second run"));

        let deny_off = set_default_explorer_with_policy_under(
            &classes,
            &backup,
            exe,
            false,
            false,
            DefaultExplorerPolicy::ForceEnabled,
        );
        assert!(matches!(deny_off, Err(AppError::Unsupported(_))));
    }

    #[test]
    fn startup_policy_force_disabled_auto_disables_and_restores_backup() {
        let (_guard, classes, backup, _policy_key) = policy_test_paths("policy_force_off");
        let dir_cmd = command_subkey_for(&classes, "Directory", "open");
        {
            let h = create_key_write_hkcu(&dir_cmd).expect("seed original handler");
            write_reg_sz(h.0, None, r#"C:\Prev\files.exe "%1""#, &dir_cmd).expect("seed");
        }

        let exe = Path::new(r"C:\Program Files\Luna Explorer\luna-explorer.exe");
        set_default_explorer_under(&classes, &backup, exe, true, false).expect("enable first");
        assert!(is_default_explorer_under(&classes, exe));

        assert!(apply_startup_policy_under(
            &classes,
            &backup,
            exe,
            false,
            DefaultExplorerPolicy::ForceDisabled
        )
        .expect("auto disable under policy 0"));
        assert!(!is_default_explorer_under(&classes, exe));
        assert!(!key_exists_hkcu(&backup));
        assert_eq!(
            read_string_value_hkcu(&dir_cmd, None).as_deref(),
            Some(r#"C:\Prev\files.exe "%1""#)
        );
        assert!(!get_status_under(&classes, exe, false).enabled);

        let deny_on = set_default_explorer_with_policy_under(
            &classes,
            &backup,
            exe,
            true,
            false,
            DefaultExplorerPolicy::ForceDisabled,
        );
        assert!(matches!(deny_on, Err(AppError::Unsupported(_))));
    }
}
