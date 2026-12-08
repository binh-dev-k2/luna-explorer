//! Search index exclusion rules and Windows Battery Saver status check.

use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::ntfs_soa::ROOT_PARENT;
use crate::ntfs_store::SearchIndex;

const ROOT_SYSTEM_DIRS: [&str; 4] = [
    "windows",
    r"programdata\package cache",
    "$recycle.bin",
    "system volume information",
];

#[derive(Default)]
pub(crate) struct SystemRules {
    temps: Vec<String>,
    current_profile: Option<String>,
}

impl SystemRules {
    pub(crate) fn from_env() -> Self {
        let mut temps = Vec::new();
        for var in ["TEMP", "TMP"] {
            if let Some(val) = std::env::var_os(var) {
                let norm = normalize_exclude(&val.to_string_lossy());
                if !norm.is_empty() && !temps.contains(&norm) {
                    temps.push(norm);
                }
            }
        }
        let current_profile = std::env::var_os("USERPROFILE")
            .map(|v| normalize_exclude(&v.to_string_lossy()))
            .filter(|s| !s.is_empty());
        Self {
            temps,
            current_profile,
        }
    }

    fn matches(&self, lower: &str) -> bool {
        if self.temps.iter().any(|t| dir_prefix(lower, t)) {
            return true;
        }
        let Some(rel) = drive_relative(lower) else {
            return false;
        };
        if ROOT_SYSTEM_DIRS.iter().any(|p| dir_prefix(rel, p)) {
            return true;
        }
        let Some(users_sub) = strip_dir(rel, "users") else {
            return false;
        };
        let (user_seg, after_user) = match users_sub.find('\\') {
            Some(i) => (&users_sub[..i], &users_sub[i + 1..]),
            None => return false,
        };
        if !dir_prefix(after_user, "appdata") {
            return false;
        }
        if dir_prefix(after_user, r"appdata\local\temp")
            || dir_prefix(after_user, r"appdata\local\microsoft\windows\inetcache")
        {
            return true;
        }
        let user_root = format!("{}\\users\\{user_seg}", &lower[..2]);
        self.current_profile
            .as_deref()
            .is_some_and(|prof| prof != user_root)
    }
}

pub fn normalize_exclude(path: &str) -> String {
    let mut s = path.trim().replace('/', "\\").to_lowercase();
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s
}

fn drive_relative(lower: &str) -> Option<&str> {
    let b = lower.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\')
        .then(|| &lower[3..])
}

fn dir_prefix(path: &str, prefix: &str) -> bool {
    path == prefix
        || (path.len() > prefix.len()
            && path.starts_with(prefix)
            && path.as_bytes()[prefix.len()] == b'\\')
}

fn strip_dir<'a>(path: &'a str, dir: &str) -> Option<&'a str> {
    (path.len() > dir.len() && path.starts_with(dir) && path.as_bytes()[dir.len()] == b'\\')
        .then(|| &path[dir.len() + 1..])
}

pub fn is_system_cache_path(path_lower: &str) -> bool {
    SystemRules::from_env().matches(path_lower)
}

pub fn should_exclude_path(
    path: &str,
    skip_system_cache: bool,
    custom_excludes_lower: &[String],
) -> bool {
    let lower = normalize_exclude(path);
    if lower.is_empty() {
        return false;
    }
    if skip_system_cache && is_system_cache_path(&lower) {
        return true;
    }
    custom_excludes_lower
        .iter()
        .any(|ex| !ex.is_empty() && dir_prefix(&lower, ex))
}

pub(crate) fn is_dir_excluded_fast(
    dir: &std::path::Path,
    skip_sys: bool,
    custom_excludes_lower: &[String],
    rules: &SystemRules,
) -> bool {
    let lower = normalize_exclude(&dir.to_string_lossy());
    if lower.is_empty() {
        return false;
    }
    if skip_sys && rules.matches(&lower) {
        return true;
    }
    custom_excludes_lower
        .iter()
        .any(|ex| !ex.is_empty() && dir_prefix(&lower, ex))
}

/// Removes excluded and system-cache entries from `index` cleanly while preserving valid parent trees.
pub fn prune_index(index: &mut SearchIndex, skip_system_cache: bool, excludes: &[String]) {
    let norm_excludes: Vec<String> = excludes
        .iter()
        .map(|s| normalize_exclude(s))
        .filter(|s| !s.is_empty())
        .collect();
    if !skip_system_cache && norm_excludes.is_empty() {
        return;
    }
    let rules = SystemRules::from_env();
    for vol in &mut index.volumes {
        let len = vol.attrs.len();
        for i in 0..len {
            if !vol.is_alive(i) {
                continue;
            }
            let name = vol.name_of(i);
            if name.is_empty()
                || name == "."
                || name == ".."
                || (name.starts_with('$') && vol.parent_id[i] == ROOT_PARENT)
            {
                vol.mark_tombstone(i);
                continue;
            }
            let Some(full) = vol.resolve_path(i) else {
                vol.mark_tombstone(i);
                continue;
            };
            let lower = normalize_exclude(&full);
            let hit_sys = skip_system_cache && rules.matches(&lower);
            let hit_custom = norm_excludes
                .iter()
                .any(|ex| !ex.is_empty() && dir_prefix(&lower, ex));
            if hit_sys || hit_custom {
                vol.mark_tombstone(i);
            }
        }
        vol.compact_tombstones();
    }
}

/// Builds or updates the NTFS index with exclusion rules applied.
pub fn build_or_update_with_rules(
    existing: Option<SearchIndex>,
    skip_system_cache: bool,
    excludes: &[String],
    cancel: &std::sync::atomic::AtomicBool,
) -> crate::ntfs_index::BuildReport {
    let mut report =
        crate::ntfs_index::build_or_update_filtered(existing, skip_system_cache, excludes, cancel);
    if !cancel.load(std::sync::atomic::Ordering::Relaxed) && !report.used_fallback {
        prune_index(&mut report.index, skip_system_cache, excludes);
    }
    report
}

/// Returns `true` when Windows Battery Saver (`Energy Saver`) is currently enabled.
pub fn is_battery_saver_on() -> bool {
    let mut st = SYSTEM_POWER_STATUS::default();
    // SAFETY: `st` is an owned stack struct filled by Win32 `GetSystemPowerStatus`.
    unsafe { GetSystemPowerStatus(&raw mut st) }.is_ok() && st.SystemStatusFlag == 1
}

#[cfg(test)]
#[path = "index_rules_tests.rs"]
mod tests;
