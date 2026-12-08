//! Dynamic user-managed color tags stored in `%LOCALAPPDATA%\Luna\tags.db`.
//! Plain UTF-8 v2 format (`# luna-tags-v2`, `@def\t<id>\t#RRGGBB\t<name>`, `<id>\t<path>`)
//! preserves atomic saves with zero external crates and remains backwards compatible with v1.

use std::path::{Path, PathBuf};

use crate::CoreError;

pub const TAG_PREFIX: &str = "tag:";
const V2_HEADER: &str = "# luna-tags-v2";

/// 10-color starter palette offered in the tag creator/editor popup.
pub const PALETTE: [(u8, u8, u8); 10] = [
    (232, 17, 35),   // Red
    (247, 99, 12),   // Orange
    (255, 185, 0),   // Yellow
    (16, 124, 16),   // Green
    (0, 153, 188),   // Teal
    (0, 120, 212),   // Blue
    (136, 23, 152),  // Purple
    (227, 0, 140),   // Pink
    (142, 86, 46),   // Brown
    (122, 117, 116), // Gray
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagDef {
    pub id: String,
    pub name: String,
    pub rgb: (u8, u8, u8),
}

pub fn default_tags() -> Vec<TagDef> {
    [
        ("red", "Red", PALETTE[0]),
        ("orange", "Orange", PALETTE[1]),
        ("yellow", "Yellow", PALETTE[2]),
        ("green", "Green", PALETTE[3]),
        ("blue", "Blue", PALETTE[5]),
        ("purple", "Purple", PALETTE[6]),
    ]
    .into_iter()
    .map(|(id, name, rgb)| TagDef {
        id: id.to_owned(),
        name: name.to_owned(),
        rgb,
    })
    .collect()
}

fn format_rgb((r, g, b): (u8, u8, u8)) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn parse_rgb(s: &str) -> Option<(u8, u8, u8)> {
    let hex = s.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

fn clean_name(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ").trim().to_owned()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagStore {
    defs: Vec<TagDef>,
    /// Stored as `(canonical_tag_id, original_path)` without duplicate `(tag, path)` pairs.
    items: Vec<(String, String)>,
}

impl TagStore {
    pub fn default_path() -> Option<PathBuf> {
        Some(
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)?
                .join("Luna")
                .join("tags.db"),
        )
    }

    pub fn with_defaults() -> Self {
        Self {
            defs: default_tags(),
            items: Vec::new(),
        }
    }

    pub fn parse(text: &str) -> Self {
        let mut store = Self::default();
        let has_v2 = text.lines().any(|raw| {
            let line = raw.trim();
            line == V2_HEADER || line.starts_with("@def\t")
        });
        if !has_v2 {
            store.defs = default_tags();
        }
        for raw in text.lines() {
            let line = raw.trim();
            let Some(rest) = line.strip_prefix("@def\t") else {
                continue;
            };
            let mut parts = rest.splitn(3, '\t');
            let (Some(id), Some(hex), Some(name)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let id = clean_name(id);
            let name = clean_name(name);
            let Some(rgb) = parse_rgb(hex) else {
                continue;
            };
            if !id.is_empty() && !name.is_empty() && store.def(&id).is_none() {
                store.defs.push(TagDef { id, name, rgb });
            }
        }
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("@def\t") {
                continue;
            }
            let Some((tag, path)) = line.split_once('\t') else {
                continue;
            };
            let Some(canonical_id) = store.def(tag.trim()).map(|d| d.id.clone()) else {
                continue;
            };
            let clean = path.trim();
            if !clean.is_empty() && !store.has(clean, &canonical_id) {
                store.items.push((canonical_id, clean.to_owned()));
            }
        }
        store
    }

    pub fn to_text(&self) -> String {
        let mut out = String::from(V2_HEADER);
        out.push('\n');
        for d in &self.defs {
            out.push_str("@def\t");
            out.push_str(&d.id);
            out.push('\t');
            out.push_str(&format_rgb(d.rgb));
            out.push('\t');
            out.push_str(&clean_name(&d.name));
            out.push('\n');
        }
        for (tag, path) in &self.items {
            out.push_str(tag);
            out.push('\t');
            out.push_str(path);
            out.push('\n');
        }
        out
    }

    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(t) => Self::parse(&t),
            Err(_) => Self::with_defaults(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        let shown = path.to_string_lossy().into_owned();
        let io = |_| CoreError::InvalidPath(shown.clone());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.to_text()).map_err(io)?;
        std::fs::rename(&tmp, path).map_err(io)
    }

    pub fn defs(&self) -> &[TagDef] {
        &self.defs
    }

    pub fn def(&self, id: &str) -> Option<&TagDef> {
        self.defs.iter().find(|t| t.id.eq_ignore_ascii_case(id))
    }

    pub fn create_tag(&mut self, name: &str, rgb: (u8, u8, u8)) -> Option<TagDef> {
        let name = clean_name(name);
        if name.is_empty() {
            return None;
        }
        let mut n = 1usize;
        let id = loop {
            let candidate = format!("t{n}");
            if self.def(&candidate).is_none() {
                break candidate;
            }
            n += 1;
        };
        let def = TagDef { id, name, rgb };
        self.defs.push(def.clone());
        Some(def)
    }

    pub fn update_tag(&mut self, id: &str, name: &str, rgb: (u8, u8, u8)) -> bool {
        let name = clean_name(name);
        if name.is_empty() {
            return false;
        }
        let Some(def) = self.defs.iter_mut().find(|t| t.id.eq_ignore_ascii_case(id)) else {
            return false;
        };
        def.name = name;
        def.rgb = rgb;
        true
    }

    pub fn delete_tag(&mut self, id: &str) -> bool {
        let Some(pos) = self.defs.iter().position(|t| t.id.eq_ignore_ascii_case(id)) else {
            return false;
        };
        self.defs.remove(pos);
        self.items.retain(|(t, _)| !t.eq_ignore_ascii_case(id));
        true
    }

    pub fn move_tag(&mut self, id: &str, delta: isize) -> bool {
        let Some(pos) = self.defs.iter().position(|t| t.id.eq_ignore_ascii_case(id)) else {
            return false;
        };
        let target = pos as isize + delta;
        if target < 0 || (target as usize) >= self.defs.len() {
            return false;
        }
        self.defs.swap(pos, target as usize);
        true
    }

    pub fn reorder_tag(&mut self, from: usize, to: usize) -> bool {
        if from >= self.defs.len() || to >= self.defs.len() || from == to {
            return false;
        }
        let item = self.defs.remove(from);
        self.defs.insert(to, item);
        true
    }

    /// Merges `source_id` into `target_id`, updating every tagged path without duplicates.
    /// Returns how many paths gained `target_id` (removed from `source_id` and deleted).
    pub fn merge_tags(&mut self, source_id: &str, target_id: &str) -> usize {
        let Some(src) = self.def(source_id).map(|d| d.id.clone()) else {
            return 0;
        };
        let Some(dst) = self.def(target_id).map(|d| d.id.clone()) else {
            return 0;
        };
        if src.eq_ignore_ascii_case(&dst) {
            return 0;
        }
        let paths = self.paths_with(&src);
        let mut added = 0usize;
        for p in paths {
            if !self.has(&p, &dst) {
                self.items.push((dst.clone(), p));
                added += 1;
            }
        }
        self.delete_tag(&src);
        added
    }

    pub fn has(&self, path: &str, tag_id: &str) -> bool {
        self.items
            .iter()
            .any(|(t, p)| t.eq_ignore_ascii_case(tag_id) && p.eq_ignore_ascii_case(path))
    }

    /// Returns all canonical tag ids assigned to `path` in `defs` order.
    pub fn tags_for(&self, path: &str) -> Vec<String> {
        self.defs
            .iter()
            .filter(|d| self.has(path, &d.id))
            .map(|d| d.id.clone())
            .collect()
    }

    /// Returns RGB tag colors assigned to `path` in `defs` order.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn colors_for(&self, path: &str) -> Vec<(u8, u8, u8)> {
        self.defs
            .iter()
            .filter(|d| self.has(path, &d.id))
            .map(|d| d.rgb)
            .collect()
    }

    /// Toggles `tag_id` on `path`; returns `true` when added and `false` when removed or unknown.
    pub fn toggle(&mut self, path: &str, tag_id: &str) -> bool {
        let Some(canonical_id) = self.def(tag_id).map(|d| d.id.clone()) else {
            return false;
        };
        if let Some(pos) = self
            .items
            .iter()
            .position(|(t, p)| *t == canonical_id && p.eq_ignore_ascii_case(path))
        {
            self.items.remove(pos);
            false
        } else if !path.trim().is_empty() {
            self.items.push((canonical_id, path.trim().to_owned()));
            true
        } else {
            false
        }
    }

    pub fn paths_with(&self, tag_id: &str) -> Vec<String> {
        self.items
            .iter()
            .filter(|(t, _)| t.eq_ignore_ascii_case(tag_id))
            .map(|(_, p)| p.clone())
            .collect()
    }

    pub fn count(&self, tag_id: &str) -> usize {
        self.items
            .iter()
            .filter(|(t, _)| t.eq_ignore_ascii_case(tag_id))
            .count()
    }

    /// Returns a lowercase-filename -> RGB list map for tagged items directly inside `dir`
    /// (`O(#tagged)` instead of scanning every entry in a huge directory).
    pub fn colors_in_dir(&self, dir: &str) -> std::collections::HashMap<String, Vec<(u8, u8, u8)>> {
        let mut map: std::collections::HashMap<String, Vec<(u8, u8, u8)>> =
            std::collections::HashMap::new();
        if self.items.is_empty() {
            return map;
        }
        let target = dir.trim_end_matches('\\');
        for (tag_id, full) in &self.items {
            let Some(parent) = crate::path::parent(full) else {
                continue;
            };
            if !parent.trim_end_matches('\\').eq_ignore_ascii_case(target) {
                continue;
            }
            let Some(name) = Path::new(full).file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(rgb) = self.def(tag_id).map(|d| d.rgb) else {
                continue;
            };
            let colors = map.entry(name.to_lowercase()).or_default();
            if !colors.contains(&rgb) {
                colors.push(rgb);
            }
        }
        map
    }
}
