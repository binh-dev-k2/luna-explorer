use crate::error::AppError;
use crate::shell::default_explorer_clsid::{
    inspect_win_e_handler, write_win_e_handler, WIN_E_REG_TARGET,
};
use crate::shell::default_explorer_reg::{
    backup_target_if_needed, command_subkey_for, create_key_write_hkcu, read_string_value_hkcu,
    remove_verb_tree, restore_target_from_backup, shell_subkey, write_reg_sz, RegTarget,
};
use serde::Serialize;
use std::path::Path;
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

const CLASSES_BASE: &str = r"Software\Classes";
const BACKUP_BASE: &str = r"Software\LunaExplorer\DefaultExplorerBackup";
const BACKUP_APP_KEY: &str = r"Software\LunaExplorer";
const DIR_TARGET: RegTarget<'static> = RegTarget {
    class_subkey: "Directory",
    verb: "open",
    backup_name: "Directory",
};
const DRV_TARGET: RegTarget<'static> = RegTarget {
    class_subkey: "Drive",
    verb: "open",
    backup_name: "Drive",
};
const LUNA_EXE_NAME: &str = "luna-explorer.exe";

fn all_targets() -> [RegTarget<'static>; 3] {
    [DIR_TARGET, DRV_TARGET, WIN_E_REG_TARGET]
}

/// Current HKCU registration state reported to the UI settings panel.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DefaultExplorerStatus {
    pub enabled: bool,
    pub debug_blocked: bool,
    pub stale_path_detected: bool,
    pub registered_command: Option<String>,
    pub current_exe: String,
}

/// Formats the Windows Explorer shell open command line for `exe_path`.
pub fn format_open_command(exe_path: &Path) -> String {
    let raw = exe_path.to_string_lossy();
    let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    format!("\"{clean}\" \"%1\"")
}

/// Extracts the executable path from a `shell\open\command` string.
pub fn extract_command_exe_path(cmd: &str) -> Option<String> {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        let exe = rest[..end].trim();
        return (!exe.is_empty()).then(|| exe.to_owned());
    }
    let exe = trimmed.split_whitespace().next()?.trim();
    (!exe.is_empty()).then(|| exe.to_owned())
}

/// Returns `true` if a `shell\open\command` points to any `luna-explorer.exe` path.
pub fn is_luna_command(cmd: &str) -> bool {
    extract_command_exe_path(cmd)
        .and_then(|exe| {
            Path::new(&exe)
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(LUNA_EXE_NAME))
        })
        .unwrap_or(false)
}

fn notify_shell_assoc_changed() {
    // SAFETY: Broadcasts `SHCNE_ASSOCCHANGED` with null pointers as documented by Win32 Shell.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

fn write_luna_handler(classes_base: &str, exe_path: &Path) -> Result<(), AppError> {
    let cmd = format_open_command(exe_path);
    for target in [DIR_TARGET, DRV_TARGET] {
        let skey = shell_subkey(classes_base, target.class_subkey);
        let shell_guard = create_key_write_hkcu(&skey)?;
        // Windows 10/11 HKCR\{Directory,Drive}\shell defaults to `"none"`, ignoring `open\command` unless overridden here.
        write_reg_sz(shell_guard.0, None, "open", &skey)?;
        let cmd_key = command_subkey_for(classes_base, target.class_subkey, target.verb);
        let guard = create_key_write_hkcu(&cmd_key)?;
        write_reg_sz(guard.0, None, &cmd, &cmd_key)?;
        // Empty `DelegateExecute` overrides Explorer's HKLM delegate on Windows 10/11.
        write_reg_sz(guard.0, Some("DelegateExecute"), "", &cmd_key)?;
    }
    write_win_e_handler(classes_base, exe_path)
}

/// Computes current `Directory`/`Drive`/`Win+E CLSID` registration status for `exe_path`.
pub fn get_status_under(
    classes_base: &str,
    exe_path: &Path,
    is_debug: bool,
) -> DefaultExplorerStatus {
    let expected = format_open_command(exe_path);
    let dir_cmd =
        read_string_value_hkcu(&command_subkey_for(classes_base, "Directory", "open"), None);
    let drv_cmd = read_string_value_hkcu(&command_subkey_for(classes_base, "Drive", "open"), None);
    let dir_shell = read_string_value_hkcu(&shell_subkey(classes_base, "Directory"), None);
    let drv_shell = read_string_value_hkcu(&shell_subkey(classes_base, "Drive"), None);
    let (clsid_ok, clsid_luna, clsid_cmd) = inspect_win_e_handler(classes_base, exe_path);
    let matches_current = |c: &Option<String>| {
        c.as_deref()
            .is_some_and(|v| v.trim().eq_ignore_ascii_case(&expected))
    };
    let is_open_verb = |s: &Option<String>| {
        s.as_deref()
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("open"))
    };
    let enabled = matches_current(&dir_cmd)
        && matches_current(&drv_cmd)
        && is_open_verb(&dir_shell)
        && is_open_verb(&drv_shell)
        && clsid_ok;
    let has_luna = dir_cmd.as_deref().is_some_and(is_luna_command)
        || drv_cmd.as_deref().is_some_and(is_luna_command)
        || clsid_luna;
    DefaultExplorerStatus {
        enabled,
        debug_blocked: is_debug,
        stale_path_detected: !enabled && has_luna,
        registered_command: dir_cmd.or(drv_cmd).or(clsid_cmd),
        current_exe: exe_path.to_string_lossy().into_owned(),
    }
}

/// Returns `true` only when Directory, Drive, and the Win+E Home CLSID all point to `exe_path`.
pub fn is_default_explorer_under(classes_base: &str, exe_path: &Path) -> bool {
    get_status_under(classes_base, exe_path, false).enabled
}

/// Returns `true` only when all three HKCU default-explorer keys match the running binary.
pub fn is_default_explorer() -> bool {
    get_default_explorer_status().enabled
}

/// Enables (backing up prior keys, blocked in debug builds) or disables/restores under `HKCU`.
pub fn set_default_explorer_under(
    classes_base: &str,
    backup_base: &str,
    exe_path: &Path,
    enabled: bool,
    is_debug: bool,
) -> Result<DefaultExplorerStatus, AppError> {
    if enabled {
        if is_debug {
            return Err(AppError::Unsupported(
                "Không thể đặt làm Explorer mặc định từ bản debug; hãy dùng bản phát hành.".into(),
            ));
        }
        for target in all_targets() {
            backup_target_if_needed(classes_base, backup_base, target)?;
        }
        write_luna_handler(classes_base, exe_path)?;
        return Ok(get_status_under(classes_base, exe_path, is_debug));
    }
    cleanup_default_explorer_under(classes_base, backup_base)?;
    Ok(get_status_under(classes_base, exe_path, is_debug))
}

/// Updates registered command paths automatically when the release binary moves to a new path.
pub fn sync_moved_exe_under(
    classes_base: &str,
    backup_base: &str,
    exe_path: &Path,
    is_debug: bool,
) -> Result<bool, AppError> {
    if is_debug {
        return Ok(false);
    }
    let status = get_status_under(classes_base, exe_path, false);
    if !status.stale_path_detected {
        return Ok(false);
    }
    for target in all_targets() {
        backup_target_if_needed(classes_base, backup_base, target)?;
    }
    write_luna_handler(classes_base, exe_path)?;
    Ok(true)
}

/// Restores `Directory`/`Drive`/`Win+E CLSID` from backups and removes any legacy `Folder` handler owned by Luna.
pub fn cleanup_default_explorer_under(
    classes_base: &str,
    backup_base: &str,
) -> Result<(), AppError> {
    for target in all_targets() {
        restore_target_from_backup(classes_base, backup_base, target)?;
    }
    let legacy_folder_cmd = command_subkey_for(classes_base, "Folder", "open");
    if read_string_value_hkcu(&legacy_folder_cmd, None).is_some_and(|val| is_luna_command(&val)) {
        remove_verb_tree(classes_base, "Folder", "open")?;
    }
    crate::shell::default_explorer_reg::try_delete_empty_key_hkcu(backup_base);
    if backup_base == BACKUP_BASE {
        crate::shell::default_explorer_reg::try_delete_empty_key_hkcu(BACKUP_APP_KEY);
    }
    Ok(())
}

/// Returns current HKCU default-explorer status for this binary.
pub fn get_default_explorer_status() -> DefaultExplorerStatus {
    let exe = std::env::current_exe().unwrap_or_default();
    get_status_under(CLASSES_BASE, &exe, cfg!(debug_assertions))
}

/// Registers (release only) or reverts HKCU `Directory` & `Drive` shell handlers, notifying Windows Shell.
pub fn set_default_explorer(enabled: bool) -> Result<DefaultExplorerStatus, AppError> {
    let exe = std::env::current_exe().map_err(|e| AppError::Internal(e.to_string()))?;
    let status = set_default_explorer_under(
        CLASSES_BASE,
        BACKUP_BASE,
        &exe,
        enabled,
        cfg!(debug_assertions),
    )?;
    notify_shell_assoc_changed();
    Ok(status)
}

/// Syncs HKCU `Directory`/`Drive` command strings if a previously registered release binary moved.
pub fn sync_default_explorer_exe_path() -> Result<bool, AppError> {
    let exe = std::env::current_exe().map_err(|e| AppError::Internal(e.to_string()))?;
    let changed = sync_moved_exe_under(CLASSES_BASE, BACKUP_BASE, &exe, cfg!(debug_assertions))?;
    if changed {
        notify_shell_assoc_changed();
    }
    Ok(changed)
}

/// Uninstaller cleanup entrypoint: restores original `Directory`/`Drive` handlers in HKCU.
pub fn cleanup_default_explorer() -> Result<(), AppError> {
    cleanup_default_explorer_under(CLASSES_BASE, BACKUP_BASE)?;
    notify_shell_assoc_changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        cleanup_default_explorer_under, format_open_command, get_status_under,
        set_default_explorer_under, sync_moved_exe_under,
    };
    use crate::error::AppError;
    use crate::fs::list::to_wide_z;
    use crate::shell::default_explorer_reg::{
        create_key_write_hkcu, key_exists_hkcu, open_key_read_hkcu, read_raw_value,
        read_string_value_hkcu, write_raw_value, write_reg_sz, HkcuTestTreeGuard,
    };
    use std::path::Path;
    use windows::Win32::System::Registry::REG_EXPAND_SZ;

    fn test_paths(tag: &str) -> (HkcuTestTreeGuard, String, String) {
        let root = format!(r"Software\LunaExplorerTest_{}_{}", std::process::id(), tag);
        let classes = format!(r"{root}\Classes");
        let backup = format!(r"{root}\Backup");
        (HkcuTestTreeGuard(root), classes, backup)
    }

    #[test]
    fn writes_only_directory_and_drive_never_folder_and_reverts_cleanly() {
        let (_guard, classes, backup) = test_paths("only_dir_drive");
        let exe = Path::new(r"C:\LunaTest\luna-explorer.exe");

        let st = set_default_explorer_under(&classes, &backup, exe, true, false).expect("enable");
        assert!(st.enabled && !st.stale_path_detected);
        assert_eq!(
            read_string_value_hkcu(&format!(r"{classes}\Directory\shell"), None).as_deref(),
            Some("open")
        );
        assert_eq!(
            read_string_value_hkcu(&format!(r"{classes}\Drive\shell"), None).as_deref(),
            Some("open")
        );
        assert!(key_exists_hkcu(&format!(
            r"{classes}\Directory\shell\open\command"
        )));
        assert!(key_exists_hkcu(&format!(
            r"{classes}\Drive\shell\open\command"
        )));
        assert!(!key_exists_hkcu(&format!(
            r"{classes}\Folder\shell\open\command"
        )));

        let reverted =
            set_default_explorer_under(&classes, &backup, exe, false, false).expect("revert");
        assert!(!reverted.enabled);
        assert!(!key_exists_hkcu(&format!(r"{classes}\Directory\shell")));
        assert!(!key_exists_hkcu(&format!(r"{classes}\Drive\shell")));
        assert!(!key_exists_hkcu(&backup));
    }

    #[test]
    fn backs_up_existing_registry_values_and_restores_exact_type_and_data_on_disable() {
        let (_guard, classes, backup) = test_paths("backup_restore");
        let dir_shell = format!(r"{classes}\Directory\shell");
        let sibling = format!(r"{dir_shell}\CustomAddon");
        let drv_shell = format!(r"{classes}\Drive\shell");
        let dir_cmd = format!(r"{dir_shell}\open\command");
        let orig_cmd = r#"%SystemRoot%\custom_files.exe "%1""#;
        let orig_wide = to_wide_z(orig_cmd);
        let orig_bytes: Vec<u8> = orig_wide.iter().flat_map(|w| w.to_le_bytes()).collect();
        {
            let _sib = create_key_write_hkcu(&sibling).expect("seed sibling verb");
            let sh = create_key_write_hkcu(&drv_shell).expect("seed Drive shell default");
            write_reg_sz(sh.0, None, "customverb", &drv_shell).expect("seed Drive verb");
            let h = create_key_write_hkcu(&dir_cmd).expect("seed pre-existing handler");
            write_raw_value(h.0, None, REG_EXPAND_SZ.0, &orig_bytes, &dir_cmd)
                .expect("seed default");
            write_reg_sz(
                h.0,
                Some("DelegateExecute"),
                "{11111111-2222-3333-4444-555555555555}",
                &dir_cmd,
            )
            .expect("seed delegate");
        }

        let exe = Path::new(r"C:\LunaTest\luna-explorer.exe");
        set_default_explorer_under(&classes, &backup, exe, true, false).expect("enable");
        set_default_explorer_under(&classes, &backup, exe, false, false).expect("disable");

        assert!(key_exists_hkcu(&sibling));
        assert_eq!(read_string_value_hkcu(&dir_shell, None), None);
        assert_eq!(
            read_string_value_hkcu(&drv_shell, None).as_deref(),
            Some("customverb")
        );
        let restored = open_key_read_hkcu(&dir_cmd).expect("original Directory key must exist");
        let def_snap = read_raw_value(restored.0, None).expect("default value restored");
        assert_eq!(def_snap.reg_type, REG_EXPAND_SZ.0);
        assert_eq!(def_snap.data, orig_bytes);

        let del_snap =
            read_raw_value(restored.0, Some("DelegateExecute")).expect("delegate restored");
        let expected_del: Vec<u8> = to_wide_z("{11111111-2222-3333-4444-555555555555}")
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect();
        assert_eq!(del_snap.data, expected_del);
        assert!(!key_exists_hkcu(&format!(
            r"{classes}\Drive\shell\open\command"
        )));
    }

    #[test]
    fn detects_and_syncs_moved_exe_path_without_overwriting_backup() {
        let (_guard, classes, backup) = test_paths("moved_exe");
        let dir_cmd = format!(r"{classes}\Directory\shell\open\command");
        let orig_bytes: Vec<u8> = to_wide_z("C:\\AltExplorer\\alt.exe \"%1\"")
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect();
        {
            let h = create_key_write_hkcu(&dir_cmd).expect("seed");
            write_reg_sz(h.0, None, "C:\\AltExplorer\\alt.exe \"%1\"", &dir_cmd).expect("write");
        }

        let v1 = Path::new(r"C:\OldDir\luna-explorer.exe");
        let v2 = Path::new(r"D:\MovedDir\luna-explorer.exe");
        set_default_explorer_under(&classes, &backup, v1, true, false).expect("enable v1");

        let stale_status = get_status_under(&classes, v2, false);
        assert!(!stale_status.enabled && stale_status.stale_path_detected);
        assert!(sync_moved_exe_under(&classes, &backup, v2, false).expect("sync v2"));

        let synced = get_status_under(&classes, v2, false);
        assert!(synced.enabled && !synced.stale_path_detected);
        assert_eq!(synced.registered_command, Some(format_open_command(v2)));

        cleanup_default_explorer_under(&classes, &backup).expect("cleanup");
        let restored = open_key_read_hkcu(&dir_cmd).expect("original restored after sync+cleanup");
        assert_eq!(
            read_raw_value(restored.0, None).expect("def").data,
            orig_bytes
        );
    }

    #[test]
    fn refuses_enabling_in_debug_build() {
        let (_guard, classes, backup) = test_paths("debug_guard");
        let exe = Path::new(r"C:\LunaTest\target\debug\luna-explorer.exe");
        let res = set_default_explorer_under(&classes, &backup, exe, true, true);
        assert!(matches!(res, Err(AppError::Unsupported(_))));
        assert!(!key_exists_hkcu(&format!(
            r"{classes}\Directory\shell\open\command"
        )));
        assert!(!key_exists_hkcu(&backup));
    }
}
