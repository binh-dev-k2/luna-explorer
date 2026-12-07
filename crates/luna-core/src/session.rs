//! Persistent window placement, tabs, and startup session recovery (`session.dat`).

use std::path::{Path, PathBuf};

use crate::{settings, CoreError};

#[path = "session_rect.rs"]
mod session_rect;
pub use session_rect::{clamp_rect, monitor_work_areas, read_window_rect};

const CURRENT_VERSION: u32 = 1;
pub const VIRTUAL_HOME: &str = "::home";
pub const VIRTUAL_RECYCLE: &str = "::recycle";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub maximized: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TabRecord {
    pub path: String,
    pub view: String,
    pub scroll: f32,
    pub columns: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionState {
    pub version: u32,
    pub window: Option<WindowRect>,
    pub last_folder: Option<String>,
    pub active_tab: usize,
    pub tabs: Vec<TabRecord>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StartupAction {
    Cli(String),
    Home,
    Folder(String),
    MissingLastFolder,
    Tabs {
        tabs: Vec<TabRecord>,
        active: usize,
        skipped: usize,
    },
}

/// `%LOCALAPPDATA%\Luna\session.dat`.
pub fn default_path() -> Option<PathBuf> {
    settings::data_dir().map(|d| d.join("session.dat"))
}

fn backup_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

fn temp_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".tmp");
    PathBuf::from(os)
}

pub fn is_virtual(path: &str) -> bool {
    path == VIRTUAL_HOME || path == VIRTUAL_RECYCLE
}

impl SessionState {
    pub fn to_text(&self) -> String {
        let mut out = format!("version={CURRENT_VERSION}\n");
        if let Some(r) = self.window {
            out.push_str(&format!(
                "window={},{},{},{},{}\n",
                r.x,
                r.y,
                r.w,
                r.h,
                u8::from(r.maximized)
            ));
        }
        if let Some(ref last) = self.last_folder {
            if !last.contains('\n') && !last.contains('\r') {
                out.push_str(&format!("last_folder={last}\n"));
            }
        }
        out.push_str(&format!("active_tab={}\n", self.active_tab));
        for t in &self.tabs {
            if !t.path.contains('\n') && !t.path.contains('\r') {
                out.push_str(&format!("tab={}|{:.2}|{}\n", t.view, t.scroll, t.path));
                let cols: Vec<&str> = t
                    .columns
                    .iter()
                    .map(String::as_str)
                    .filter(|c| {
                        !c.is_empty() && !c.contains('\n') && !c.contains('\r') && !c.contains('|')
                    })
                    .collect();
                if !cols.is_empty() {
                    out.push_str(&format!("tabcols={}\n", cols.join("|")));
                }
            }
        }
        out
    }

    pub fn parse_checked(text: &str) -> Result<Self, CoreError> {
        let mut state = Self {
            version: 0,
            ..Default::default()
        };
        let mut saw_version = false;
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                return Err(CoreError::InvalidPath("corrupt session line".into()));
            };
            match k.trim() {
                "version" => {
                    let ver: u32 = v
                        .trim()
                        .parse()
                        .map_err(|_| CoreError::InvalidPath("bad session version".into()))?;
                    if ver == 0 || ver > CURRENT_VERSION {
                        return Err(CoreError::InvalidPath("unsupported session version".into()));
                    }
                    state.version = ver;
                    saw_version = true;
                }
                "window" => {
                    let parts: Vec<&str> = v.trim().split(',').collect();
                    if parts.len() != 5 {
                        return Err(CoreError::InvalidPath("bad window rect".into()));
                    }
                    let x = parts[0]
                        .parse()
                        .map_err(|_| CoreError::InvalidPath("x".into()))?;
                    let y = parts[1]
                        .parse()
                        .map_err(|_| CoreError::InvalidPath("y".into()))?;
                    let w = parts[2]
                        .parse()
                        .map_err(|_| CoreError::InvalidPath("w".into()))?;
                    let h = parts[3]
                        .parse()
                        .map_err(|_| CoreError::InvalidPath("h".into()))?;
                    let maximized = parts[4] == "1";
                    if w > 0 && h > 0 {
                        state.window = Some(WindowRect {
                            x,
                            y,
                            w,
                            h,
                            maximized,
                        });
                    }
                }
                "last_folder" => {
                    let p = v.trim();
                    if !p.is_empty() {
                        state.last_folder = Some(p.to_owned());
                    }
                }
                "active_tab" => {
                    state.active_tab = v
                        .trim()
                        .parse()
                        .map_err(|_| CoreError::InvalidPath("bad active_tab".into()))?;
                }
                "tab" => {
                    let mut it = v.splitn(3, '|');
                    let view = it
                        .next()
                        .ok_or_else(|| CoreError::InvalidPath("tab view".into()))?
                        .trim()
                        .to_owned();
                    let scroll: f32 = it
                        .next()
                        .ok_or_else(|| CoreError::InvalidPath("tab scroll".into()))?
                        .trim()
                        .parse()
                        .unwrap_or(0.0f32)
                        .max(0.0);
                    let path = it
                        .next()
                        .ok_or_else(|| CoreError::InvalidPath("tab path".into()))?
                        .trim()
                        .to_owned();
                    if !path.is_empty() {
                        state.tabs.push(TabRecord {
                            path,
                            view,
                            scroll,
                            columns: Vec::new(),
                        });
                    }
                }
                "tabcols" => {
                    if let Some(last) = state.tabs.last_mut() {
                        last.columns = v
                            .split('|')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect();
                    }
                }
                _ => {}
            }
        }
        if !saw_version {
            return Err(CoreError::InvalidPath("missing session version".into()));
        }
        Ok(state)
    }

    /// Loads `path`, falling back to `path.bak` when missing or corrupt.
    pub fn load(path: &Path) -> Self {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Ok(state) = Self::parse_checked(&text) {
                return state;
            }
        }
        if let Ok(bak) = std::fs::read_to_string(backup_path(path)) {
            if let Ok(state) = Self::parse_checked(&bak) {
                return state;
            }
        }
        Self::default()
    }

    /// Atomically writes `session.dat.tmp`, backs up existing valid `session.dat` -> `.bak`,
    /// and renames `.tmp` -> `session.dat` serialized across threads.
    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = SAVE_LOCK.lock().ok();
        let shown = path.to_string_lossy().into_owned();
        let io = |_| CoreError::InvalidPath(shown.clone());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let tmp = temp_path(path);
        std::fs::write(&tmp, self.to_text()).map_err(io)?;
        if let Ok(prev) = std::fs::read_to_string(path) {
            if Self::parse_checked(&prev).is_ok() {
                let _ = std::fs::copy(path, backup_path(path));
            }
        }
        std::fs::rename(&tmp, path).map_err(io)
    }
}

/// Decides what Luna should open at launch: CLI target wins over `StartupMode`.
pub fn resolve_startup(
    cli_has_target: bool,
    cli_target: &str,
    mode: u8,
    session: &SessionState,
    exists: impl Fn(&str) -> bool,
) -> StartupAction {
    if cli_has_target && !cli_target.is_empty() {
        return StartupAction::Cli(cli_target.to_owned());
    }
    match mode {
        1 => match session.last_folder.as_deref() {
            Some(p) if is_virtual(p) || exists(p) => StartupAction::Folder(p.to_owned()),
            Some(_) => StartupAction::MissingLastFolder,
            None => StartupAction::Home,
        },
        2 => {
            if session.tabs.is_empty() {
                return StartupAction::Home;
            }
            let mut kept = Vec::with_capacity(session.tabs.len());
            let mut skipped = 0usize;
            let mut active = 0usize;
            for (idx, t) in session.tabs.iter().enumerate() {
                if is_virtual(&t.path) || exists(&t.path) {
                    if idx <= session.active_tab {
                        active = kept.len();
                    }
                    kept.push(t.clone());
                } else {
                    skipped += 1;
                }
            }
            if kept.is_empty() {
                if skipped > 0 {
                    StartupAction::MissingLastFolder
                } else {
                    StartupAction::Home
                }
            } else {
                StartupAction::Tabs {
                    active: active.min(kept.len() - 1),
                    tabs: kept,
                    skipped,
                }
            }
        }
        _ => StartupAction::Home,
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
