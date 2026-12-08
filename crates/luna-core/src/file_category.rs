//! File categorization (`Category` & `Type` facets), O(N) directory statistics, and filter specs.

use std::collections::HashMap;

use crate::FileEntry;

/// High-level file category used by the Filter popover and stats counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(usize)]
pub enum FileCategory {
    Folders = 0,
    CodeAndScripts = 1,
    ImagesAndGraphics = 2,
    Documents = 3,
    Applications = 4,
    Videos = 5,
    Fonts = 6,
    Models3D = 7,
    Archives = 8,
    Materials = 9,
    CadAndBim = 10,
    Audio = 11,
    Others = 12,
}

pub const CATEGORIES: [FileCategory; 13] = [
    FileCategory::Folders,
    FileCategory::CodeAndScripts,
    FileCategory::ImagesAndGraphics,
    FileCategory::Documents,
    FileCategory::Applications,
    FileCategory::Videos,
    FileCategory::Fonts,
    FileCategory::Models3D,
    FileCategory::Archives,
    FileCategory::Materials,
    FileCategory::CadAndBim,
    FileCategory::Audio,
    FileCategory::Others,
];

impl FileCategory {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Folders => "Folders",
            Self::CodeAndScripts => "Code & Scripts",
            Self::ImagesAndGraphics => "Images & Graphics",
            Self::Documents => "Documents",
            Self::Applications => "Applications",
            Self::Videos => "Videos",
            Self::Fonts => "Fonts",
            Self::Models3D => "3D Models",
            Self::Archives => "Archives",
            Self::Materials => "Materials",
            Self::CadAndBim => "CAD & BIM",
            Self::Audio => "Audio",
            Self::Others => "Others",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Folders => "folders",
            Self::CodeAndScripts => "code",
            Self::ImagesAndGraphics => "images",
            Self::Documents => "docs",
            Self::Applications => "apps",
            Self::Videos => "videos",
            Self::Fonts => "fonts",
            Self::Models3D => "3d",
            Self::Archives => "archives",
            Self::Materials => "materials",
            Self::CadAndBim => "cad",
            Self::Audio => "audio",
            Self::Others => "others",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        Some(match s {
            "folders" => Self::Folders,
            "code" => Self::CodeAndScripts,
            "images" => Self::ImagesAndGraphics,
            "docs" => Self::Documents,
            "apps" => Self::Applications,
            "videos" => Self::Videos,
            "fonts" => Self::Fonts,
            "3d" => Self::Models3D,
            "archives" => Self::Archives,
            "materials" => Self::Materials,
            "cad" => Self::CadAndBim,
            "audio" => Self::Audio,
            "others" => Self::Others,
            _ => return None,
        })
    }
}

/// Zero-alloc extension slice (not lowercased; empty for folders and extensionless files).
pub fn ext_raw(name: &str, is_dir: bool) -> &str {
    if is_dir {
        return "";
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext,
        _ => "",
    }
}

/// Classifies a directory entry into one of [`FileCategory`].
pub fn classify(entry: &FileEntry) -> FileCategory {
    if entry.is_dir {
        return FileCategory::Folders;
    }
    let ext = ext_raw(&entry.name, false);
    if ext.is_empty() {
        return FileCategory::Others;
    }
    let lower = ext.to_ascii_lowercase();
    classify_ext(&lower)
}

/// Classifies a lowercase extension (without dot) into a file category.
pub fn classify_ext(ext: &str) -> FileCategory {
    match ext {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "pyw" | "go" | "java"
        | "kt" | "kts" | "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "php" | "rb" | "swift"
        | "lua" | "sh" | "bash" | "zsh" | "ps1" | "psm1" | "bat" | "cmd" | "sql" | "html"
        | "htm" | "css" | "scss" | "sass" | "less" | "json" | "jsonc" | "toml" | "yaml" | "yml"
        | "xml" | "ini" | "cfg" | "conf" | "vue" | "svelte" | "astro" | "dart" | "r" | "pl"
        | "ex" | "exs" | "zig" | "nim" => FileCategory::CodeAndScripts,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "cur" | "svg" | "tiff"
        | "tif" | "heic" | "heif" | "avif" | "jxl" | "tga" | "exr" | "hdr" | "psd" | "ai"
        | "eps" | "raw" | "cr2" | "nef" | "arw" | "dng" | "qoi" | "dds" => {
            FileCategory::ImagesAndGraphics
        }
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
        | "rtf" | "txt" | "md" | "markdown" | "csv" | "tsv" | "epub" | "log" | "tex" => {
            FileCategory::Documents
        }
        "exe" | "msi" | "msix" | "appx" | "lnk" | "dll" | "sys" | "drv" | "com" | "scr" | "apk"
        | "deb" | "rpm" | "dmg" | "pkg" | "jar" => FileCategory::Applications,
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v" | "wmv" | "flv" | "mpg" | "mpeg"
        | "ts_vid" | "m2ts" | "3gp" | "vob" | "ogv" => FileCategory::Videos,
        "ttf" | "otf" | "ttc" | "woff" | "woff2" | "eot" | "fon" => FileCategory::Fonts,
        "obj" | "fbx" | "glb" | "gltf" | "blend" | "stl" | "dae" | "3ds" | "ply" | "usd"
        | "usda" | "usdc" | "usdz" | "max" | "ma" | "mb" | "c4d" | "zpr" | "lwo" | "abc" => {
            FileCategory::Models3D
        }
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "tgz" | "tbz2" | "txz"
        | "iso" | "cab" | "wim" => FileCategory::Archives,
        "mtl" | "mat" | "sbs" | "sbsar" | "sppr" | "spmtl" | "vmt" | "c4dmat" => {
            FileCategory::Materials
        }
        "dwg" | "dxf" | "dgn" | "step" | "stp" | "iges" | "igs" | "ifc" | "rvt" | "rfa" | "rte"
        | "skp" | "sat" | "ipt" | "iam" | "sldprt" | "sldasm" | "3dm" | "catpart" | "nwd"
        | "nwc" => FileCategory::CadAndBim,
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "wma" | "aiff" | "aif"
        | "mid" | "midi" => FileCategory::Audio,
        _ => FileCategory::Others,
    }
}

/// Active Category and Type (extension) checklist filter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterSpec {
    pub categories: Vec<FileCategory>,
    pub extensions: Vec<String>,
}

impl FilterSpec {
    pub fn is_empty(&self) -> bool {
        self.categories.is_empty() && self.extensions.is_empty()
    }

    pub fn count(&self) -> usize {
        self.categories.len() + self.extensions.len()
    }

    pub fn clear(&mut self) {
        self.categories.clear();
        self.extensions.clear();
    }

    pub fn has_category(&self, cat: FileCategory) -> bool {
        self.categories.contains(&cat)
    }

    pub fn has_extension(&self, ext: &str) -> bool {
        self.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext))
    }

    pub fn toggle_category(&mut self, cat: FileCategory) {
        if let Some(pos) = self.categories.iter().position(|&c| c == cat) {
            self.categories.remove(pos);
        } else {
            self.categories.push(cat);
            self.categories.sort_unstable();
        }
    }

    pub fn toggle_extension(&mut self, ext: &str) {
        let low = ext.to_ascii_lowercase();
        if let Some(pos) = self.extensions.iter().position(|e| e == &low) {
            self.extensions.remove(pos);
        } else {
            self.extensions.push(low);
            self.extensions.sort_unstable();
        }
    }

    /// Union of checked categories and checked extensions (`true` when filter is empty).
    pub fn matches(&self, entry: &FileEntry) -> bool {
        if self.is_empty() {
            return true;
        }
        let cat_ok = !self.categories.is_empty() && self.categories.contains(&classify(entry));
        if cat_ok {
            return true;
        }
        if self.extensions.is_empty() || entry.is_dir {
            return false;
        }
        let ext = ext_raw(&entry.name, false);
        self.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext))
    }

    pub fn to_compact(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut parts = Vec::new();
        if !self.categories.is_empty() {
            let cats: Vec<&str> = self.categories.iter().map(|c| c.code()).collect();
            parts.push(format!("c:{}", cats.join(",")));
        }
        if !self.extensions.is_empty() {
            let exts: Vec<&str> = self
                .extensions
                .iter()
                .map(|e| if e.is_empty() { "<none>" } else { e.as_str() })
                .collect();
            parts.push(format!("e:{}", exts.join(",")));
        }
        parts.join(";")
    }

    pub fn from_compact(s: &str) -> Self {
        let mut out = Self::default();
        for seg in s.split(';') {
            if let Some(rest) = seg.strip_prefix("c:") {
                for code in rest.split(',') {
                    if let Some(c) = FileCategory::from_code(code.trim()) {
                        if !out.categories.contains(&c) {
                            out.categories.push(c);
                        }
                    }
                }
            } else if let Some(rest) = seg.strip_prefix("e:") {
                for raw in rest.split(',') {
                    let ext = if raw == "<none>" {
                        String::new()
                    } else {
                        raw.trim().to_ascii_lowercase()
                    };
                    if !out.extensions.contains(&ext) {
                        out.extensions.push(ext);
                    }
                }
            }
        }
        out.categories.sort_unstable();
        out.extensions.sort_unstable();
        out
    }
}

/// O(N) category and extension counts computed from the unfiltered listing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CategoryStats {
    pub total: usize,
    pub counts: [usize; 13],
    pub extensions: Vec<(String, usize)>,
}

impl CategoryStats {
    pub fn compute(entries: &[FileEntry]) -> Self {
        let mut counts = [0usize; 13];
        let mut ext_map: HashMap<String, usize> = HashMap::new();
        for e in entries {
            let cat = classify(e);
            counts[cat as usize] += 1;
            if !e.is_dir {
                let ext = ext_raw(&e.name, false).to_ascii_lowercase();
                *ext_map.entry(ext).or_insert(0) += 1;
            }
        }
        let mut extensions: Vec<(String, usize)> = ext_map.into_iter().collect();
        extensions.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Self {
            total: entries.len(),
            counts,
            extensions,
        }
    }

    pub fn count_of(&self, cat: FileCategory) -> usize {
        self.counts[cat as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, is_dir: bool) -> FileEntry {
        FileEntry::new(name.to_owned(), is_dir, 100, 0, 0, 0)
    }

    #[test]
    fn classifies_all_thirteen_categories() {
        assert_eq!(classify(&file("src", true)), FileCategory::Folders);
        assert_eq!(
            classify(&file("main.RS", false)),
            FileCategory::CodeAndScripts
        );
        assert_eq!(
            classify(&file("hero.WEBP", false)),
            FileCategory::ImagesAndGraphics
        );
        assert_eq!(classify(&file("spec.pdf", false)), FileCategory::Documents);
        assert_eq!(
            classify(&file("luna.exe", false)),
            FileCategory::Applications
        );
        assert_eq!(classify(&file("clip.mp4", false)), FileCategory::Videos);
        assert_eq!(classify(&file("Inter.woff2", false)), FileCategory::Fonts);
        assert_eq!(classify(&file("mesh.FBX", false)), FileCategory::Models3D);
        assert_eq!(classify(&file("pack.7z", false)), FileCategory::Archives);
        assert_eq!(
            classify(&file("wood.sbsar", false)),
            FileCategory::Materials
        );
        assert_eq!(classify(&file("floor.dwg", false)), FileCategory::CadAndBim);
        assert_eq!(classify(&file("song.flac", false)), FileCategory::Audio);
        assert_eq!(classify(&file("data.bin", false)), FileCategory::Others);
    }

    #[test]
    fn stats_filter_and_compact_round_trip() {
        let list = vec![
            file("Assets", true),
            file("font_a.ttf", false),
            file("font_b.OTF", false),
            file("pic.png", false),
            file("Makefile", false),
        ];
        let stats = CategoryStats::compute(&list);
        assert_eq!(stats.total, 5);
        assert_eq!(stats.count_of(FileCategory::Folders), 1);
        assert_eq!(stats.count_of(FileCategory::Fonts), 2);
        assert_eq!(stats.count_of(FileCategory::ImagesAndGraphics), 1);
        assert_eq!(stats.count_of(FileCategory::Others), 1);
        assert_eq!(stats.extensions.len(), 4);

        let mut spec = FilterSpec::default();
        spec.toggle_category(FileCategory::Fonts);
        spec.toggle_extension("png");
        let matched: Vec<&str> = list
            .iter()
            .filter(|e| spec.matches(e))
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(matched, vec!["font_a.ttf", "font_b.OTF", "pic.png"]);

        let encoded = spec.to_compact();
        assert_eq!(FilterSpec::from_compact(&encoded), spec);
    }
}
