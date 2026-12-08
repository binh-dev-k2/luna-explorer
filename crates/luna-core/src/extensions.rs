//! Extensions registry and persistent enable/disable config (`%LOCALAPPDATA%\Luna\extensions.tsv`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExtId {
    BatchRename,
    SmartExtract,
    ImageConverter,
    DuplicateFinder,
}

pub const ALL_EXTS: [ExtId; 4] = [
    ExtId::BatchRename,
    ExtId::SmartExtract,
    ExtId::ImageConverter,
    ExtId::DuplicateFinder,
];

impl ExtId {
    pub const fn code(self) -> &'static str {
        match self {
            Self::BatchRename => "batch_rename",
            Self::SmartExtract => "smart_extract",
            Self::ImageConverter => "image_converter",
            Self::DuplicateFinder => "duplicate_finder",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        Some(match s.trim() {
            "batch_rename" => Self::BatchRename,
            "smart_extract" => Self::SmartExtract,
            "image_converter" => Self::ImageConverter,
            "duplicate_finder" => Self::DuplicateFinder,
            _ => return None,
        })
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::BatchRename => "Batch Rename",
            Self::SmartExtract => "Smart Extract",
            Self::ImageConverter => "Image Converter",
            Self::DuplicateFinder => "Duplicate Finder",
        }
    }

    pub const fn summary(self) -> &'static str {
        match self {
            Self::BatchRename => "Rename multiple files with prefix, case, replace and numbering",
            Self::SmartExtract => "Flatten or smart-group archive contents by file priority rules",
            Self::ImageConverter => "Convert batches of images to WebP, PNG, JPEG, BMP or TIFF",
            Self::DuplicateFinder => "Find duplicate files by size and content hash safely",
        }
    }

    pub const fn glyph(self) -> &'static str {
        match self {
            Self::BatchRename => "\u{E8AC}",
            Self::SmartExtract => "\u{F12B}",
            Self::ImageConverter => "\u{EB9F}",
            Self::DuplicateFinder => "\u{E8C8}",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtRegistry {
    disabled: HashSet<ExtId>,
}

impl ExtRegistry {
    pub fn default_path() -> Option<PathBuf> {
        crate::settings::data_dir().map(|d| d.join("extensions.tsv"))
    }

    pub fn load_default() -> Self {
        Self::default_path()
            .as_deref()
            .map(Self::load)
            .unwrap_or_default()
    }

    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Self {
        let mut reg = Self::default();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((code, state)) = line.split_once('\t') {
                if let Some(id) = ExtId::from_code(code) {
                    if state.trim() == "0" {
                        reg.disabled.insert(id);
                    } else {
                        reg.disabled.remove(&id);
                    }
                }
            }
        }
        reg
    }

    pub fn to_tsv(&self) -> String {
        let mut out = String::from("# id\tenabled\n");
        for &id in &ALL_EXTS {
            let v = u8::from(self.is_enabled(id));
            out.push_str(&format!("{}\t{v}\n", id.code()));
        }
        out
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, self.to_tsv())
    }

    pub fn save_default(&self) {
        if let Some(p) = Self::default_path() {
            let _ = self.save(&p);
        }
    }

    pub fn is_enabled(&self, id: ExtId) -> bool {
        !self.disabled.contains(&id)
    }

    pub fn toggle(&mut self, id: ExtId) -> bool {
        let next = !self.is_enabled(id);
        if next {
            self.disabled.remove(&id);
        } else {
            self.disabled.insert(id);
        }
        next
    }

    pub fn enabled_count(&self) -> usize {
        ALL_EXTS.iter().filter(|&&id| self.is_enabled(id)).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn toggles_and_round_trips_registry() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("extensions.tsv");
        let mut reg = ExtRegistry::default();
        assert_eq!(reg.enabled_count(), 4);
        assert!(!reg.toggle(ExtId::ImageConverter));
        assert_eq!(reg.enabled_count(), 3);
        assert!(!reg.is_enabled(ExtId::ImageConverter));
        reg.save(&path).unwrap();

        let loaded = ExtRegistry::load(&path);
        assert_eq!(loaded, reg);
    }
}
