//! Classifies why opening a folder failed so Luna can explain the exact reason and action.

use std::path::Path;

use crate::drive_info::{query_drive_details, BitLockerState};
use crate::CoreError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderAccessReason {
    OtherAccount,
    LegacyJunction { target: Option<String> },
    AdminRequired,
    SystemProtected,
    BitLockerLocked { drive: String },
    NetworkAuthRequired { path: String },
    NotFound,
    Other(String),
}

#[derive(Clone, Debug, Default)]
pub struct ErrorProbe {
    pub current_user: Option<String>,
    pub junction_target: Option<String>,
    pub bitlocker_locked: bool,
}

const SYSTEM_PROTECTED_NAMES: &[&str] = &[
    "system volume information",
    "windowsapps",
    "$recycle.bin",
    "recovery",
    "config.msi",
];

const LEGACY_JUNCTION_NAMES: &[&str] = &[
    "documents and settings",
    "application data",
    "local settings",
    "my documents",
    "start menu",
    "sendto",
    "nethood",
    "printhood",
    "templates",
    "cookies",
];

/// Probes Windows metadata off the UI thread and returns the structured access reason.
pub fn probe_and_classify(path: &str, err: &CoreError) -> FolderAccessReason {
    let junction_target = resolve_reparse_target(path);
    let current_user = std::env::var("USERNAME").ok();
    let bitlocker_locked = drive_root_of(path)
        .map(|r| query_drive_details(&r).bitlocker == BitLockerState::Locked)
        .unwrap_or(false);
    classify_folder_error(
        path,
        err,
        &ErrorProbe {
            current_user,
            junction_target,
            bitlocker_locked,
        },
    )
}

/// Pure classifier mapping path + error + probe info into a concrete [`FolderAccessReason`].
pub fn classify_folder_error(
    path: &str,
    err: &CoreError,
    probe: &ErrorProbe,
) -> FolderAccessReason {
    if probe.bitlocker_locked {
        if let Some(drive) = drive_root_of(path) {
            return FolderAccessReason::BitLockerLocked { drive };
        }
    }
    match err {
        CoreError::AuthFailed(p) => FolderAccessReason::NetworkAuthRequired { path: p.clone() },
        CoreError::NotFound(_) => FolderAccessReason::NotFound,
        CoreError::AccessDenied(_) => classify_access_denied(path, probe),
        CoreError::Win32 { code, .. } if matches!(*code, 5 | 0x8007_0005) => {
            classify_access_denied(path, probe)
        }
        CoreError::Win32 { code, .. } if matches!(*code, 0x8031_0000 | 6000) => {
            let drive = drive_root_of(path).unwrap_or_else(|| path.to_owned());
            FolderAccessReason::BitLockerLocked { drive }
        }
        CoreError::Win32 { code, .. } if matches!(*code, 86 | 1219 | 1244 | 1326) => {
            FolderAccessReason::NetworkAuthRequired {
                path: path.to_owned(),
            }
        }
        CoreError::NetworkUnavailable(p) if p.starts_with("\\\\") => {
            FolderAccessReason::NetworkAuthRequired { path: p.clone() }
        }
        _ => FolderAccessReason::Other(err.to_string()),
    }
}

fn classify_access_denied(path: &str, probe: &ErrorProbe) -> FolderAccessReason {
    if probe.junction_target.is_some() || is_legacy_junction_name(path) {
        return FolderAccessReason::LegacyJunction {
            target: probe
                .junction_target
                .clone()
                .or_else(|| fallback_junction_target(path)),
        };
    }
    if is_system_protected_path(path) {
        return FolderAccessReason::SystemProtected;
    }
    if is_other_user_profile(path, probe.current_user.as_deref()) {
        return FolderAccessReason::OtherAccount;
    }
    FolderAccessReason::AdminRequired
}

fn drive_root_of(path: &str) -> Option<String> {
    let b = path.trim().as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        .then(|| format!("{}:\\", b[0].to_ascii_uppercase() as char))
}

fn is_system_protected_path(path: &str) -> bool {
    path.trim_end_matches('\\').split('\\').any(|seg| {
        SYSTEM_PROTECTED_NAMES
            .iter()
            .any(|s| seg.eq_ignore_ascii_case(s))
    })
}

fn is_legacy_junction_name(path: &str) -> bool {
    let leaf = path
        .trim_end_matches('\\')
        .rsplit('\\')
        .next()
        .unwrap_or("");
    LEGACY_JUNCTION_NAMES
        .iter()
        .any(|j| leaf.eq_ignore_ascii_case(j))
}

fn fallback_junction_target(path: &str) -> Option<String> {
    let leaf = path.trim_end_matches('\\').rsplit('\\').next()?;
    let drive = drive_root_of(path)?;
    if leaf.eq_ignore_ascii_case("Documents and Settings") {
        return Some(format!("{drive}Users"));
    }
    if leaf.eq_ignore_ascii_case("All Users") {
        return Some(format!("{drive}ProgramData"));
    }
    if leaf.eq_ignore_ascii_case("Application Data") {
        return std::env::var("APPDATA").ok();
    }
    if leaf.eq_ignore_ascii_case("Local Settings") {
        return std::env::var("LOCALAPPDATA").ok();
    }
    if leaf.eq_ignore_ascii_case("My Documents") {
        return std::env::var("USERPROFILE")
            .ok()
            .map(|p| format!("{p}\\Documents"));
    }
    None
}

fn is_other_user_profile(path: &str, current_user: Option<&str>) -> bool {
    let lower = path.replace('/', "\\");
    let segs: Vec<&str> = lower.split('\\').filter(|s| !s.is_empty()).collect();
    let Some(idx) = segs.iter().position(|s| s.eq_ignore_ascii_case("Users")) else {
        return false;
    };
    let Some(owner) = segs.get(idx + 1) else {
        return false;
    };
    if owner.eq_ignore_ascii_case("Public") || owner.eq_ignore_ascii_case("Default") {
        return false;
    }
    current_user.is_some_and(|me| !owner.eq_ignore_ascii_case(me))
}

fn resolve_reparse_target(path: &str) -> Option<String> {
    let p = Path::new(path);
    let meta = std::fs::symlink_metadata(p).ok()?;
    if !meta.file_type().is_symlink() {
        // Also check Windows reparse point attribute directly (junctions on some paths).
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
            return None;
        }
    }
    let resolved = std::fs::read_link(p).ok()?;
    let s = resolved.to_string_lossy().into_owned();
    Some(s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_all_folder_error_reasons() {
        let den = CoreError::AccessDenied("x".into());
        assert_eq!(
            classify_folder_error(
                r"C:\Users\Alice\Documents",
                &den,
                &ErrorProbe {
                    current_user: Some("Bob".into()),
                    ..Default::default()
                }
            ),
            FolderAccessReason::OtherAccount
        );
        assert_eq!(
            classify_folder_error(
                r"C:\Documents and Settings",
                &den,
                &ErrorProbe {
                    junction_target: Some(r"C:\Users".into()),
                    ..Default::default()
                }
            ),
            FolderAccessReason::LegacyJunction {
                target: Some(r"C:\Users".into())
            }
        );
        assert_eq!(
            classify_folder_error(
                r"C:\System Volume Information",
                &den,
                &ErrorProbe::default()
            ),
            FolderAccessReason::SystemProtected
        );
        assert_eq!(
            classify_folder_error(
                r"C:\Program Files\WindowsApps",
                &den,
                &ErrorProbe::default()
            ),
            FolderAccessReason::SystemProtected
        );
        assert_eq!(
            classify_folder_error(
                r"D:\Secret",
                &den,
                &ErrorProbe {
                    bitlocker_locked: true,
                    ..Default::default()
                }
            ),
            FolderAccessReason::BitLockerLocked {
                drive: r"D:\".into()
            }
        );
        assert_eq!(
            classify_folder_error(
                r"C:\Windows\System32\LogFiles\WMI\RtBackup",
                &den,
                &ErrorProbe::default()
            ),
            FolderAccessReason::AdminRequired
        );
        assert_eq!(
            classify_folder_error(
                r"\\nas\private",
                &CoreError::AuthFailed(r"\\nas\private".into()),
                &ErrorProbe::default()
            ),
            FolderAccessReason::NetworkAuthRequired {
                path: r"\\nas\private".into()
            }
        );
        assert_eq!(
            classify_folder_error(
                r"D:\Deleted",
                &CoreError::NotFound(r"D:\Deleted".into()),
                &ErrorProbe::default()
            ),
            FolderAccessReason::NotFound
        );
    }
}
