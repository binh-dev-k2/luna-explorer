//! Multi-page sidebar pins stored in `%LOCALAPPDATA%\Luna\sidebar_pages.tsv`.
//! When only 1 page exists, keeps the classic sidebar layout identically.

use std::path::{Path, PathBuf};

use crate::settings::data_dir;
use crate::CoreError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarPage {
    pub id: String,
    pub name: String,
    pub pins: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarPages {
    pub pages: Vec<SidebarPage>,
    pub active: usize,
}

impl Default for SidebarPages {
    fn default() -> Self {
        Self::with_default_pins(Vec::new())
    }
}

impl SidebarPages {
    pub fn default_path() -> Option<PathBuf> {
        data_dir().map(|d| d.join("sidebar_pages.tsv"))
    }

    pub fn with_default_pins(pins: Vec<String>) -> Self {
        Self {
            pages: vec![SidebarPage {
                id: "p1".to_owned(),
                name: "Default".to_owned(),
                pins,
            }],
            active: 0,
        }
    }

    pub fn load(path: &Path, legacy_pins: &[String]) -> Self {
        match std::fs::read_to_string(path) {
            Ok(t) => Self::parse(&t, legacy_pins),
            Err(_) => Self::with_default_pins(legacy_pins.to_vec()),
        }
    }

    pub fn parse(text: &str, legacy_pins: &[String]) -> Self {
        let mut active = 0usize;
        let mut pages: Vec<SidebarPage> = Vec::new();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("@active\t") {
                if let Ok(idx) = rest.trim().parse::<usize>() {
                    active = idx;
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("@page\t") {
                let mut parts = rest.splitn(2, '\t');
                let (Some(id), Some(name)) = (parts.next(), parts.next()) else {
                    continue;
                };
                let (id, name) = (clean(id), clean(name));
                if !id.is_empty() && !name.is_empty() && !pages.iter().any(|p| p.id == id) {
                    pages.push(SidebarPage {
                        id,
                        name,
                        pins: Vec::new(),
                    });
                }
                continue;
            }
            if let Some((pid, folder)) = line.split_once('\t') {
                let folder = clean(folder);
                if let Some(pg) = pages.iter_mut().find(|p| p.id == pid.trim()) {
                    if !folder.is_empty()
                        && !pg.pins.iter().any(|x| x.eq_ignore_ascii_case(&folder))
                    {
                        pg.pins.push(folder);
                    }
                }
            }
        }
        if pages.is_empty() {
            return Self::with_default_pins(legacy_pins.to_vec());
        }
        let active = active.min(pages.len() - 1);
        Self { pages, active }
    }

    pub fn to_text(&self) -> String {
        let mut out = format!("@active\t{}\n", self.active);
        for pg in &self.pages {
            out.push_str(&format!("@page\t{}\t{}\n", pg.id, clean(&pg.name)));
        }
        for pg in &self.pages {
            for pin in &pg.pins {
                out.push_str(&format!("{}\t{pin}\n", pg.id));
            }
        }
        out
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

    pub fn active_page(&self) -> &SidebarPage {
        &self.pages[self.active.min(self.pages.len().saturating_sub(1))]
    }

    pub fn active_pins(&self) -> &[String] {
        &self.active_page().pins
    }

    pub fn select(&mut self, idx: usize) -> bool {
        if idx < self.pages.len() && idx != self.active {
            self.active = idx;
            true
        } else {
            false
        }
    }

    pub fn add_page(&mut self, name: &str) -> Option<usize> {
        let name = clean(name);
        if name.is_empty() {
            return None;
        }
        let mut n = 1usize;
        let id = loop {
            let cand = format!("p{n}");
            if !self.pages.iter().any(|p| p.id == cand) {
                break cand;
            }
            n += 1;
        };
        self.pages.push(SidebarPage {
            id,
            name,
            pins: Vec::new(),
        });
        let idx = self.pages.len() - 1;
        self.active = idx;
        Some(idx)
    }

    pub fn rename_page(&mut self, idx: usize, name: &str) -> bool {
        let name = clean(name);
        let Some(pg) = self.pages.get_mut(idx) else {
            return false;
        };
        if name.is_empty() {
            return false;
        }
        pg.name = name;
        true
    }

    pub fn delete_page(&mut self, idx: usize) -> bool {
        if self.pages.len() <= 1 || idx >= self.pages.len() {
            return false;
        }
        self.pages.remove(idx);
        if self.active >= self.pages.len() {
            self.active = self.pages.len() - 1;
        }
        true
    }

    pub fn move_page(&mut self, idx: usize, delta: isize) -> bool {
        let target = idx as isize + delta;
        if target < 0 || (target as usize) >= self.pages.len() || idx >= self.pages.len() {
            return false;
        }
        let t = target as usize;
        self.pages.swap(idx, t);
        if self.active == idx {
            self.active = t;
        } else if self.active == t {
            self.active = idx;
        }
        true
    }

    pub fn pin_to(&mut self, idx: usize, folder: &str) -> bool {
        let folder = clean(folder);
        let Some(pg) = self.pages.get_mut(idx) else {
            return false;
        };
        if folder.is_empty() || pg.pins.iter().any(|p| p.eq_ignore_ascii_case(&folder)) {
            return false;
        }
        pg.pins.push(folder);
        true
    }

    pub fn unpin_from(&mut self, idx: usize, folder: &str) -> bool {
        let Some(pg) = self.pages.get_mut(idx) else {
            return false;
        };
        let before = pg.pins.len();
        pg.pins.retain(|p| !p.eq_ignore_ascii_case(folder));
        pg.pins.len() != before
    }

    pub fn move_pin(&mut self, page_idx: usize, pin_idx: usize, delta: isize) -> bool {
        let Some(pg) = self.pages.get_mut(page_idx) else {
            return false;
        };
        let target = pin_idx as isize + delta;
        if target < 0 || (target as usize) >= pg.pins.len() || pin_idx >= pg.pins.len() {
            return false;
        }
        pg.pins.swap(pin_idx, target as usize);
        true
    }
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_adds_renames_reorders_and_persists_pages() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sidebar_pages.tsv");
        let mut sp = SidebarPages::with_default_pins(vec![r"D:\Work".into()]);
        assert_eq!(sp.pages.len(), 1);

        let p2 = sp.add_page("Personal").unwrap();
        assert_eq!(p2, 1);
        assert_eq!(sp.active, 1);
        assert!(sp.pin_to(p2, r"D:\Photos"));
        assert!(!sp.pin_to(p2, r"d:\photos"));
        assert!(sp.rename_page(p2, "Home Stuff"));
        assert!(sp.move_page(1, -1));
        assert_eq!(sp.pages[0].name, "Home Stuff");
        assert_eq!(sp.active, 0);

        sp.save(&db).unwrap();
        let reloaded = SidebarPages::load(&db, &[]);
        assert_eq!(reloaded, sp);

        assert!(sp.delete_page(0));
        assert!(!sp.delete_page(0));
    }
}
