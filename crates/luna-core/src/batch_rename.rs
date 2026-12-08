//! Pure batch-rename rules, live conflict-checked preview, and undoable execution.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::ops::{self, OpOutcome};
use crate::ops_track::Change;
use crate::task_ops::TaskControl;
use crate::CoreError;
use windows::Win32::Foundation::HWND;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaseFormat {
    #[default]
    Keep,
    Lower,
    Upper,
    Title,
}

impl CaseFormat {
    pub const ALL: [Self; 4] = [Self::Keep, Self::Lower, Self::Upper, Self::Title];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Keep => "Keep",
            Self::Lower => "lowercase",
            Self::Upper => "UPPERCASE",
            Self::Title => "Title Case",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Keep => Self::Lower,
            Self::Lower => Self::Upper,
            Self::Upper => Self::Title,
            Self::Title => Self::Keep,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameRule {
    pub prefix: String,
    pub suffix: String,
    pub format: CaseFormat,
    pub find: String,
    pub replace: String,
    pub remove: String,
    pub auto_number: bool,
    pub start_num: u32,
    pub pad_digits: usize,
}

impl Default for RenameRule {
    fn default() -> Self {
        Self {
            prefix: String::new(),
            suffix: String::new(),
            format: CaseFormat::Keep,
            find: String::new(),
            replace: String::new(),
            remove: String::new(),
            auto_number: false,
            start_num: 1,
            pad_digits: 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewRow {
    pub src_path: String,
    pub dir: String,
    pub old_name: String,
    pub new_name: String,
    pub is_dir: bool,
    pub changed: bool,
    pub error: Option<&'static str>,
}

fn split_name(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, ext),
        _ => (name, ""),
    }
}

fn to_title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut new_word = true;
    for ch in s.chars() {
        if !ch.is_alphanumeric() {
            new_word = true;
            out.push(ch);
        } else if new_word {
            out.extend(ch.to_uppercase());
            new_word = false;
        } else {
            out.extend(ch.to_lowercase());
        }
    }
    out
}

fn transform_stem(stem: &str, idx: usize, rule: &RenameRule) -> String {
    let mut s = stem.to_owned();
    if !rule.remove.is_empty() {
        s = s.replace(&rule.remove, "");
    }
    if !rule.find.is_empty() {
        s = s.replace(&rule.find, &rule.replace);
    }
    s = match rule.format {
        CaseFormat::Keep => s,
        CaseFormat::Lower => s.to_lowercase(),
        CaseFormat::Upper => s.to_uppercase(),
        CaseFormat::Title => to_title_case(&s),
    };
    let num_part = if rule.auto_number {
        let n = rule.start_num.saturating_add(idx as u32);
        let w = rule.pad_digits.clamp(1, 6);
        format!("_{n:0w$}")
    } else {
        String::new()
    };
    format!("{}{}{}{}", rule.prefix, s, rule.suffix, num_part)
}

/// Computes live old->new preview rows for `(full_path, is_dir)` and marks collisions/errors.
pub fn build_preview(items: &[(String, bool)], rule: &RenameRule) -> Vec<PreviewRow> {
    let mut rows: Vec<PreviewRow> = Vec::with_capacity(items.len());
    let mut seen_per_dir: HashMap<String, HashMap<String, usize>> = HashMap::new();
    let batch_srcs: HashSet<String> = items.iter().map(|(p, _)| p.to_lowercase()).collect();

    for (idx, (src_path, is_dir)) in items.iter().enumerate() {
        let p = Path::new(src_path);
        let old_name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| src_path.clone());
        let dir = p
            .parent()
            .map(|d| d.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (stem, ext) = split_name(&old_name, *is_dir);
        let new_stem = transform_stem(stem, idx, rule);
        let candidate = if ext.is_empty() {
            new_stem
        } else {
            format!("{new_stem}.{ext}")
        };
        let (new_name, mut error) = match ops::validate_name(&candidate) {
            Ok(valid) => (valid, None),
            Err(msg) => (candidate, Some(msg)),
        };
        let changed = new_name != old_name;
        if error.is_none() && changed {
            let target = Path::new(&dir).join(&new_name);
            let target_key = target.to_string_lossy().to_lowercase();
            if target.exists() && !batch_srcs.contains(&target_key) {
                error = Some("Target name already exists");
            }
        }
        let dir_counts = seen_per_dir.entry(dir.to_lowercase()).or_default();
        *dir_counts.entry(new_name.to_lowercase()).or_insert(0) += 1;
        rows.push(PreviewRow {
            src_path: src_path.clone(),
            dir,
            old_name,
            new_name,
            is_dir: *is_dir,
            changed,
            error,
        });
    }

    for row in &mut rows {
        if row.error.is_none() {
            let dup = seen_per_dir
                .get(&row.dir.to_lowercase())
                .and_then(|m| m.get(&row.new_name.to_lowercase()))
                .copied()
                .unwrap_or(0);
            if dup > 1 {
                row.error = Some("Duplicate output name");
            }
        }
    }
    rows
}

/// Applies valid changed rows sequentially via `IFileOperation`, returning undoable `Change`s.
pub fn execute_batch_rename(
    rows: &[PreviewRow],
    owner: Option<HWND>,
    ctrl: &TaskControl,
    mut on_step: impl FnMut(usize, usize),
) -> Result<(Vec<Change>, bool), CoreError> {
    let pending: Vec<&PreviewRow> = rows
        .iter()
        .filter(|r| r.changed && r.error.is_none())
        .collect();
    let total = pending.len();
    let mut all_changes = Vec::with_capacity(total);
    for (idx, row) in pending.iter().enumerate() {
        if !ctrl.checkpoint() {
            return Ok((all_changes, true));
        }
        let (outcome, ch) = ops::rename_tracked(&row.src_path, &row.new_name, owner, false)?;
        all_changes.extend(ch);
        on_step(idx + 1, total);
        if outcome == OpOutcome::Aborted {
            return Ok((all_changes, true));
        }
    }
    Ok((all_changes, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn preview_transforms_case_find_remove_and_numbering() {
        let rule = RenameRule {
            prefix: "pre_".into(),
            suffix: "_v2".into(),
            format: CaseFormat::Title,
            find: "draft".into(),
            replace: "final".into(),
            remove: "tmp ".into(),
            auto_number: true,
            start_num: 1,
            pad_digits: 3,
        };
        let items = vec![
            (r"D:\work\tmp draft report.txt".into(), false),
            (r"D:\work\asset".into(), true),
        ];
        let rows = build_preview(&items, &rule);
        assert_eq!(rows[0].new_name, "pre_Final Report_v2_001.txt");
        assert_eq!(rows[1].new_name, "pre_Asset_v2_002");
        assert!(rows.iter().all(|r| r.error.is_none()));
    }

    #[test]
    fn preview_detects_duplicates_and_invalid_chars() {
        let rule = RenameRule {
            find: "b".into(),
            replace: "a".into(),
            ..Default::default()
        };
        let rows = build_preview(
            &[(r"D:\x\a.txt".into(), false), (r"D:\x\b.txt".into(), false)],
            &rule,
        );
        assert_eq!(rows[0].error, Some("Duplicate output name"));
        assert_eq!(rows[1].error, Some("Duplicate output name"));

        let bad_rule = RenameRule {
            prefix: "bad/".into(),
            ..Default::default()
        };
        let bad = build_preview(&[(r"D:\x\a.txt".into(), false)], &bad_rule);
        assert!(bad[0].error.is_some());
    }

    #[test]
    fn executes_rename_with_tempdir_and_undo_changes() {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        // SAFETY: Initializing STA COM on this test thread for IFileOperation.
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let dir = tempdir().unwrap();
        let a = dir.path().join("one.txt");
        let b = dir.path().join("two.txt");
        std::fs::write(&a, "1").unwrap();
        std::fs::write(&b, "2").unwrap();
        let rule = RenameRule {
            prefix: "x_".into(),
            ..Default::default()
        };
        let rows = build_preview(
            &[
                (a.to_string_lossy().into_owned(), false),
                (b.to_string_lossy().into_owned(), false),
            ],
            &rule,
        );
        let ctrl = TaskControl::new();
        let mut steps = 0;
        let (ch, cancelled) = execute_batch_rename(&rows, None, &ctrl, |d, _| steps = d).unwrap();
        assert!(!cancelled);
        assert_eq!(steps, 2);
        assert_eq!(ch.len(), 2);
        assert!(dir.path().join("x_one.txt").exists());
        assert!(dir.path().join("x_two.txt").exists());
        if com.is_ok() {
            // SAFETY: Balances CoInitializeEx above.
            unsafe { CoUninitialize() };
        }
    }
}
