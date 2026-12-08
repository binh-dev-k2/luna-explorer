//! Smart archive extraction: single-wrapper stripping, Flatten mode, and Smart Grouping by extension rules.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::ops::{self, OpKind, OpRequest};
use crate::task_ops::TaskControl;
use crate::{archive, CoreError};
use windows::Win32::Foundation::HWND;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExtractMode {
    Flatten,
    #[default]
    SmartGrouping,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupingRule {
    pub folder: String,
    pub exts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmartExtractConfig {
    pub mode: ExtractMode,
    pub root_exts: Vec<String>,
    pub groups: Vec<GroupingRule>,
    pub open_output: bool,
    pub recycle_archive: bool,
    pub out_dir: Option<String>,
}

impl Default for SmartExtractConfig {
    fn default() -> Self {
        Self {
            mode: ExtractMode::SmartGrouping,
            root_exts: [
                "exe", "bat", "cmd", "url", "txt", "obj", "fbx", "glb", "gltf",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            groups: vec![
                GroupingRule {
                    folder: "Map".into(),
                    exts: [
                        "png", "jpg", "jpeg", "webp", "tga", "exr", "hdr", "tif", "dds",
                    ]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                },
                GroupingRule {
                    folder: "Docs".into(),
                    exts: ["pdf", "md", "doc", "docx"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                },
            ],
            open_output: true,
            recycle_archive: false,
            out_dir: None,
        }
    }
}

/// Strips a redundant single top-level directory shared by every entry inside an archive.
pub fn single_wrapper_prefix(rel_paths: &[String]) -> Option<String> {
    let mut prefix: Option<String> = None;
    for raw in rel_paths {
        let trimmed = raw.trim_start_matches('/').trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let (head, _rest) = trimmed.split_once('/')?;
        match &prefix {
            None => prefix = Some(head.to_owned()),
            Some(p) if p.eq_ignore_ascii_case(head) => {}
            Some(_) => return None,
        }
    }
    prefix
}

fn free_rel_name(used: &mut HashSet<String>, dir: &str, name: &str) -> String {
    let key = |candidate: &str| {
        if dir.is_empty() {
            candidate.to_ascii_lowercase()
        } else {
            format!(
                "{}/{}",
                dir.to_ascii_lowercase(),
                candidate.to_ascii_lowercase()
            )
        }
    };
    if used.insert(key(name)) {
        return name.to_owned();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    for n in 2..10_000u32 {
        let cand = format!("{stem} ({n}){ext}");
        if used.insert(key(&cand)) {
            return cand;
        }
    }
    name.to_owned()
}

/// Plans `(source_rel, target_rel)` mapping for a list of extracted file paths.
pub fn plan_extract_paths(files: &[String], cfg: &SmartExtractConfig) -> Vec<(String, String)> {
    let wrapper = single_wrapper_prefix(files);
    let mut used: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(files.len());

    for raw in files {
        let clean = raw.replace('\\', "/");
        let stripped = match &wrapper {
            Some(w) => clean
                .trim_start_matches('/')
                .strip_prefix(&format!("{w}/"))
                .unwrap_or(&clean)
                .to_owned(),
            None => clean.trim_start_matches('/').to_owned(),
        };
        let file_name = stripped.rsplit('/').next().unwrap_or(&stripped);
        if file_name.is_empty() {
            continue;
        }
        let ext = file_name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        let target_dir = match cfg.mode {
            ExtractMode::Flatten => String::new(),
            ExtractMode::SmartGrouping => {
                if !ext.is_empty() && cfg.root_exts.iter().any(|x| x.eq_ignore_ascii_case(&ext)) {
                    String::new()
                } else if let Some(grp) = cfg.groups.iter().find(|g| {
                    !ext.is_empty() && g.exts.iter().any(|x| x.eq_ignore_ascii_case(&ext))
                }) {
                    grp.folder.clone()
                } else {
                    "Others".to_owned()
                }
            }
        };
        let unique = free_rel_name(&mut used, &target_dir, file_name);
        let target_rel = if target_dir.is_empty() {
            unique
        } else {
            format!("{target_dir}/{unique}")
        };
        out.push((raw.clone(), target_rel));
    }
    out
}

fn collect_files(root: &Path, cur: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(cur) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            collect_files(root, &p, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// Extracts `archives` using `cfg` (supporting Pause/Cancel via `ctrl`). Returns created output folders.
pub fn execute_smart_extract(
    archives: &[String],
    cfg: &SmartExtractConfig,
    owner: Option<HWND>,
    ctrl: &TaskControl,
    on_step: impl FnMut(usize, usize),
) -> Result<(Vec<String>, bool), CoreError> {
    execute_smart_extract_with_password(archives, cfg, owner, ctrl, None, on_step)
}

/// Extracts `archives` using `cfg` with an optional non-persisted archive password.
pub fn execute_smart_extract_with_password(
    archives: &[String],
    cfg: &SmartExtractConfig,
    owner: Option<HWND>,
    ctrl: &TaskControl,
    password: Option<&str>,
    mut on_step: impl FnMut(usize, usize),
) -> Result<(Vec<String>, bool), CoreError> {
    let total = archives.len();
    let mut outputs = Vec::new();
    let mut to_recycle = Vec::new();

    for (idx, arch) in archives.iter().enumerate() {
        if !ctrl.checkpoint() {
            return Ok((outputs, true));
        }
        let p = Path::new(arch);
        let parent = p
            .parent()
            .map(|d| d.to_string_lossy().into_owned())
            .unwrap_or_default();
        let stem = p
            .file_stem()
            .map_or_else(|| "Extracted".into(), |s| s.to_string_lossy().into_owned());
        let out_root: PathBuf = match &cfg.out_dir {
            Some(dir) if !dir.trim().is_empty() => {
                Path::new(dir).join(archive::free_name(dir, &stem, ""))
            }
            _ => Path::new(&parent).join(archive::free_name(&parent, &stem, "")),
        };
        let stage = out_root.with_file_name(format!(".luna_stage_{}_{idx}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stage);
        if let Err(e) = archive::extract_into_with_password(p, &stage, password) {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(e);
        }

        let mut rels = Vec::new();
        collect_files(&stage, &stage, &mut rels);
        let plan = plan_extract_paths(&rels, cfg);
        std::fs::create_dir_all(&out_root)
            .map_err(|_| CoreError::AccessDenied(out_root.to_string_lossy().into_owned()))?;
        let motw = std::fs::read(format!("{arch}:Zone.Identifier")).ok();
        let mut moved_map: HashMap<String, PathBuf> = HashMap::new();
        for (src_rel, dst_rel) in plan {
            if !ctrl.checkpoint() {
                let _ = std::fs::remove_dir_all(&stage);
                return Ok((outputs, true));
            }
            let src_file = stage.join(src_rel.replace('/', "\\"));
            let dst_file = out_root.join(dst_rel.replace('/', "\\"));
            if let Some(dp) = dst_file.parent() {
                let _ = std::fs::create_dir_all(dp);
            }
            if std::fs::rename(&src_file, &dst_file).is_err() {
                std::fs::copy(&src_file, &dst_file)
                    .map_err(|e| CoreError::InvalidPath(e.to_string()))?;
                let _ = std::fs::remove_file(&src_file);
            }
            if let Some(ref z) = motw {
                let _ = std::fs::write(format!("{}:Zone.Identifier", dst_file.display()), z);
            }
            moved_map.insert(dst_rel, dst_file);
        }
        let _ = std::fs::remove_dir_all(&stage);
        outputs.push(out_root.to_string_lossy().into_owned());
        to_recycle.push(arch.clone());
        on_step(idx + 1, total);
    }

    if cfg.recycle_archive && !to_recycle.is_empty() {
        let _ = ops::perform_tracked(
            &OpRequest {
                kind: OpKind::Recycle,
                sources: to_recycle,
                dest: None,
            },
            owner,
            false,
        );
    }
    Ok((outputs, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn flatten_and_smart_grouping_plan_correctly() {
        let files = vec![
            "Pack/a/diffuse.png".into(),
            "Pack/b/diffuse.png".into(),
            "Pack/mesh.fbx".into(),
            "Pack/readme.dat".into(),
        ];
        assert_eq!(single_wrapper_prefix(&files), Some("Pack".into()));
        let flat = plan_extract_paths(
            &files,
            &SmartExtractConfig {
                mode: ExtractMode::Flatten,
                ..Default::default()
            },
        );
        let flat_targets: Vec<&str> = flat.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(
            flat_targets,
            vec!["diffuse.png", "diffuse (2).png", "mesh.fbx", "readme.dat"]
        );

        let grouped = plan_extract_paths(&files, &SmartExtractConfig::default());
        let grp_targets: Vec<&str> = grouped.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(
            grp_targets,
            vec![
                "Map/diffuse.png",
                "Map/diffuse (2).png",
                "mesh.fbx",
                "Others/readme.dat"
            ]
        );
    }

    #[test]
    fn executes_smart_extract_on_real_zip() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("inner");
        std::fs::create_dir(&src).unwrap();
        std::fs::write(src.join("albedo.png"), "img").unwrap();
        std::fs::write(src.join("hero.fbx"), "mesh").unwrap();
        std::fs::write(src.join("notes.xyz"), "misc").unwrap();
        let d = dir.path().to_string_lossy().into_owned();
        let zip = archive::compress(&d, &["inner".into()], "pack.zip").unwrap();
        let ctrl = TaskControl::new();
        let (outs, cancelled) = execute_smart_extract(
            &[zip],
            &SmartExtractConfig::default(),
            None,
            &ctrl,
            |_, _| {},
        )
        .unwrap();
        assert!(!cancelled);
        let out = Path::new(&outs[0]);
        assert!(out.join("Map").join("albedo.png").exists());
        assert!(out.join("hero.fbx").exists());
        assert!(out.join("Others").join("notes.xyz").exists());
    }
}
