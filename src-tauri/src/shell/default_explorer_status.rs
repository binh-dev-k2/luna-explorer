use crate::shell::default_explorer::{format_open_command, is_luna_command};
use crate::shell::default_explorer_clsid::inspect_win_e_details;
use crate::shell::default_explorer_reg::{
    command_subkey_for, read_string_value_hkcu, shell_subkey,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Administrative policy state read from `HKLM\Software\Policies\LunaExplorer`.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum DefaultExplorerPolicy {
    #[default]
    UserChoice,
    ForceEnabled,
    ForceDisabled,
}

/// Detailed HKCU default-explorer classification shown in Settings UI.
#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DefaultExplorerState {
    Enabled,
    Disabled,
    Hijacked,
    StalePath,
    PolicyDisabled,
    PolicyEnabled,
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
    pub state: DefaultExplorerState,
    pub policy: DefaultExplorerPolicy,
}

fn matches_cmd(cmd: &Option<String>, expected: &str) -> bool {
    cmd.as_deref()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case(expected))
}

fn is_open_verb(shell_default: &Option<String>) -> bool {
    shell_default
        .as_deref()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("open"))
}

fn is_non_luna_cmd(cmd: &Option<String>) -> bool {
    cmd.as_deref()
        .map(str::trim)
        .is_some_and(|v| !v.is_empty() && !is_luna_command(v))
}

fn has_non_open_verb(shell_default: &Option<String>) -> bool {
    shell_default
        .as_deref()
        .map(str::trim)
        .is_some_and(|v| !v.is_empty() && !v.eq_ignore_ascii_case("open"))
}

fn compute_user_state(all_ok: bool, hijacked: bool, has_luna: bool) -> DefaultExplorerState {
    if all_ok {
        DefaultExplorerState::Enabled
    } else if hijacked {
        DefaultExplorerState::Hijacked
    } else if has_luna {
        DefaultExplorerState::StalePath
    } else {
        DefaultExplorerState::Disabled
    }
}

/// Computes `DefaultExplorerStatus` under `classes_base` combined with `policy`.
pub(crate) fn build_status_under(
    classes_base: &str,
    exe_path: &Path,
    is_debug: bool,
    policy: DefaultExplorerPolicy,
) -> DefaultExplorerStatus {
    let expected = format_open_command(exe_path);
    let dir_cmd =
        read_string_value_hkcu(&command_subkey_for(classes_base, "Directory", "open"), None);
    let drv_cmd = read_string_value_hkcu(&command_subkey_for(classes_base, "Drive", "open"), None);
    let dir_shell = read_string_value_hkcu(&shell_subkey(classes_base, "Directory"), None);
    let drv_shell = read_string_value_hkcu(&shell_subkey(classes_base, "Drive"), None);
    let (clsid_ok, clsid_luna, clsid_cmd, clsid_del) =
        inspect_win_e_details(classes_base, exe_path);

    let all_ok = matches_cmd(&dir_cmd, &expected)
        && matches_cmd(&drv_cmd, &expected)
        && is_open_verb(&dir_shell)
        && is_open_verb(&drv_shell)
        && clsid_ok;
    let has_luna = dir_cmd.as_deref().is_some_and(is_luna_command)
        || drv_cmd.as_deref().is_some_and(is_luna_command)
        || clsid_luna;
    let hijacked = is_non_luna_cmd(&dir_cmd)
        || is_non_luna_cmd(&drv_cmd)
        || is_non_luna_cmd(&clsid_cmd)
        || has_non_open_verb(&dir_shell)
        || has_non_open_verb(&drv_shell)
        || clsid_del
            .as_deref()
            .map(str::trim)
            .is_some_and(|v| !v.is_empty());

    let state = match policy {
        DefaultExplorerPolicy::ForceDisabled => DefaultExplorerState::PolicyDisabled,
        DefaultExplorerPolicy::ForceEnabled => DefaultExplorerState::PolicyEnabled,
        DefaultExplorerPolicy::UserChoice => compute_user_state(all_ok, hijacked, has_luna),
    };
    let enabled = match policy {
        DefaultExplorerPolicy::ForceDisabled => false,
        _ => all_ok,
    };

    DefaultExplorerStatus {
        enabled,
        debug_blocked: is_debug,
        stale_path_detected: match policy {
            DefaultExplorerPolicy::ForceDisabled => false,
            DefaultExplorerPolicy::ForceEnabled => !all_ok && has_luna,
            DefaultExplorerPolicy::UserChoice => matches!(state, DefaultExplorerState::StalePath),
        },
        registered_command: dir_cmd.or(drv_cmd).or(clsid_cmd),
        current_exe: exe_path.to_string_lossy().into_owned(),
        state,
        policy,
    }
}

#[cfg(test)]
mod tests {
    use super::{build_status_under, DefaultExplorerPolicy, DefaultExplorerState};
    use crate::shell::default_explorer::set_default_explorer_under;
    use crate::shell::default_explorer_clsid::{WIN_E_CLASS_SUBKEY, WIN_E_VERB};
    use crate::shell::default_explorer_reg::{
        command_subkey_for, create_key_write_hkcu, shell_subkey, write_reg_sz, HkcuTestTreeGuard,
    };
    use std::path::Path;

    fn status_test_paths(tag: &str) -> (HkcuTestTreeGuard, String, String) {
        let root = format!(r"Software\LunaExplorerTest_{}_{}", std::process::id(), tag);
        let classes = format!(r"{root}\Classes");
        let backup = format!(r"{root}\Backup");
        (HkcuTestTreeGuard(root), classes, backup)
    }

    #[test]
    fn classifies_disabled_enabled_stale_and_policy_states() {
        let (_guard, classes, backup) = status_test_paths("states_basic");
        let exe = Path::new(r"C:\LunaTest\luna-explorer.exe");
        let moved = Path::new(r"D:\Moved\luna-explorer.exe");

        let off = build_status_under(&classes, exe, false, DefaultExplorerPolicy::UserChoice);
        assert_eq!(off.state, DefaultExplorerState::Disabled);
        assert!(!off.enabled && !off.stale_path_detected);

        set_default_explorer_under(&classes, &backup, exe, true, false).expect("enable");
        let on = build_status_under(&classes, exe, false, DefaultExplorerPolicy::UserChoice);
        assert_eq!(on.state, DefaultExplorerState::Enabled);
        assert!(on.enabled);

        let stale = build_status_under(&classes, moved, false, DefaultExplorerPolicy::UserChoice);
        assert_eq!(stale.state, DefaultExplorerState::StalePath);
        assert!(stale.stale_path_detected && !stale.enabled);

        let locked_off =
            build_status_under(&classes, exe, false, DefaultExplorerPolicy::ForceDisabled);
        assert_eq!(locked_off.state, DefaultExplorerState::PolicyDisabled);
        assert!(!locked_off.enabled && !locked_off.stale_path_detected);

        let locked_on =
            build_status_under(&classes, exe, false, DefaultExplorerPolicy::ForceEnabled);
        assert_eq!(locked_on.state, DefaultExplorerState::PolicyEnabled);
        assert!(locked_on.enabled);
    }

    #[test]
    fn classifies_hijacked_when_other_app_or_delegate_or_verb_overrides() {
        let (_guard, classes, backup) = status_test_paths("states_hijack");
        let exe = Path::new(r"C:\LunaTest\luna-explorer.exe");

        // Case 1: Other file manager owns Directory open\command.
        let dir_cmd = command_subkey_for(&classes, "Directory", "open");
        {
            let h = create_key_write_hkcu(&dir_cmd).expect("seed dir hijack");
            write_reg_sz(h.0, None, r#"C:\Other\files.exe "%1""#, &dir_cmd).expect("write");
        }
        let st1 = build_status_under(&classes, exe, false, DefaultExplorerPolicy::UserChoice);
        assert_eq!(st1.state, DefaultExplorerState::Hijacked);
        assert!(!st1.stale_path_detected);

        // Case 2: Luna enabled, then DelegateExecute overwritten on Win+E CLSID.
        set_default_explorer_under(&classes, &backup, exe, true, false).expect("enable");
        let clsid_cmd = command_subkey_for(&classes, WIN_E_CLASS_SUBKEY, WIN_E_VERB);
        {
            let h = create_key_write_hkcu(&clsid_cmd).expect("clsid key");
            write_reg_sz(h.0, Some("DelegateExecute"), "{other-delegate}", &clsid_cmd)
                .expect("write delegate");
        }
        let st2 = build_status_under(&classes, exe, false, DefaultExplorerPolicy::UserChoice);
        assert_eq!(st2.state, DefaultExplorerState::Hijacked);

        // Case 3: Restore DelegateExecute, hijack Directory\shell default verb.
        {
            let h = create_key_write_hkcu(&clsid_cmd).expect("clsid repair");
            write_reg_sz(h.0, Some("DelegateExecute"), "", &clsid_cmd).expect("repair");
        }
        let dir_shell = shell_subkey(&classes, "Directory");
        {
            let h = create_key_write_hkcu(&dir_shell).expect("dir shell");
            write_reg_sz(h.0, None, "other_verb", &dir_shell).expect("override verb");
        }
        let st3 = build_status_under(&classes, exe, false, DefaultExplorerPolicy::UserChoice);
        assert_eq!(st3.state, DefaultExplorerState::Hijacked);
    }
}
