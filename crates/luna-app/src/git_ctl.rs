//! Background Git status controller, repo trust prompt, session timeout guard, and watcher debounce.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::i18n::ts;
use luna_core::git::{
    badges_in_dir, find_repo_root, query_repo_status, GitBadge, GitRunOutcome, RepoStatus,
};
use luna_core::git_trust::{GitTrustStore, TrustDecision};
use luna_render::px_rect;
use luna_ui::palette::on_accent;
use luna_ui::theme::palette;
use luna_ui::Painter;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer};

pub(super) const WM_GIT_READY: u32 = WM_APP + 29;
pub(super) const GIT_DEBOUNCE_TIMER: usize = 0x4C57;
const GIT_TIMEOUT_MS: u64 = 1500;
const GIT_DEBOUNCE_MS: u32 = 350;

pub(super) struct GitMsg {
    pub repo_key: String,
    pub outcome: GitRunOutcome,
}

pub(super) struct GitState {
    pub trust: GitTrustStore,
    trust_path: Option<PathBuf>,
    pub cache: HashMap<String, RepoStatus>,
    pub timed_out: HashSet<String>,
    pub current_repo: Option<PathBuf>,
    pub dir_badges: HashMap<String, GitBadge>,
    pub prompt_repo: Option<PathBuf>,
    pub prompt_hot: Option<bool>, // Some(true)=Allow, Some(false)=Deny
    pub in_flight: Option<(String, Arc<AtomicBool>)>,
    tx: Sender<GitMsg>,
    rx: Receiver<GitMsg>,
    debounce_repo: Option<PathBuf>,
}

impl GitState {
    pub fn load() -> Self {
        let trust_path = GitTrustStore::default_path();
        let trust = trust_path
            .as_deref()
            .map(GitTrustStore::load)
            .unwrap_or_default();
        let (tx, rx) = channel();
        Self {
            trust,
            trust_path,
            cache: HashMap::new(),
            timed_out: HashSet::new(),
            current_repo: None,
            dir_badges: HashMap::new(),
            prompt_repo: None,
            prompt_hot: None,
            in_flight: None,
            tx,
            rx,
            debounce_repo: None,
        }
    }

    pub fn save_trust(&self) {
        if let Some(p) = &self.trust_path {
            let _ = self.trust.save(p);
        }
    }

    pub fn cancel_in_flight(&mut self) {
        if let Some((_, c)) = self.in_flight.take() {
            c.store(true, Ordering::Relaxed);
        }
    }
}

pub fn repo_key(p: &std::path::Path) -> String {
    p.to_string_lossy()
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

pub(super) type RectTuple = (f32, f32, f32, f32);

/// Compact inline badge banner `(banner_rect, allow_rect, deny_rect)` at the top of the list.
pub fn prompt_layout(x: f32, y: f32, w: f32, s: f32) -> (RectTuple, RectTuple, RectTuple) {
    let h = 34.0 * s;
    let bw = 78.0 * s;
    let pad = 8.0 * s;
    let deny = (x + w - pad - bw, y + 5.0 * s, x + w - pad, y + h - 5.0 * s);
    let allow = (
        deny.0 - 6.0 * s - bw,
        y + 5.0 * s,
        deny.0 - 6.0 * s,
        y + h - 5.0 * s,
    );
    ((x, y, x + w, y + h), allow, deny)
}

pub fn paint_prompt(
    p: &mut Painter,
    repo: &std::path::Path,
    x: f32,
    y: f32,
    w: f32,
    hot: Option<bool>,
) {
    let (s, pal, fonts) = (p.scale, palette(), p.fonts);
    let (bar, allow, deny) = prompt_layout(x, y, w, s);
    p.fill(px_rect(bar.0, bar.1, bar.2, bar.3), pal.surface);
    p.fill(px_rect(bar.0, bar.3 - s, bar.2, bar.3), pal.stroke);
    let name = repo
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| repo.to_string_lossy().into_owned());
    let msg = if crate::i18n::vi() {
        format!("Hiện trạng thái Git cho kho lưu trữ \"{name}\"?")
    } else {
        format!("Show Git status for repository \"{name}\"?")
    };
    p.text(
        &msg,
        &fonts.caption_left,
        px_rect(bar.0 + 12.0 * s, bar.1, allow.0 - 8.0 * s, bar.3),
        pal.text,
    );
    for (r, is_allow, lbl) in [(allow, true, ts("Allow")), (deny, false, ts("Don't show"))] {
        let hovered = hot == Some(is_allow);
        let bg = if is_allow {
            if hovered {
                pal.hover
            } else {
                pal.accent
            }
        } else if hovered {
            pal.hover
        } else {
            pal.card
        };
        let fg = if is_allow && !hovered {
            on_accent(pal.accent)
        } else {
            pal.text
        };
        p.fill_round(px_rect(r.0, r.1, r.2, r.3), 5.0 * s, bg);
        p.text(lbl, &fonts.header_center, px_rect(r.0, r.1, r.2, r.3), fg);
    }
}

impl App {
    pub(super) fn sync_git_for_current_dir(&mut self, force_refresh: bool) {
        self.view2.git.dir_badges.clear();
        self.view2.git.prompt_repo = None;
        self.view2.git.current_repo = None;
        if !crate::display::opts().git_status
            || self.is_home()
            || self.is_recycle()
            || self.is_tag_view()
            || self.is_zip_view()
            || self.is_mtp_view()
            || self.model.path.starts_with(r"\\")
        {
            return;
        }
        let Some(root) = find_repo_root(std::path::Path::new(&self.model.path)) else {
            return;
        };
        let key = repo_key(&root);
        self.view2.git.current_repo = Some(root.clone());
        if self.view2.git.timed_out.contains(&key) {
            return;
        }
        match self.view2.git.trust.get(&root) {
            None => {
                self.view2.git.prompt_repo = Some(root);
                self.dirty_chrome = true;
            }
            Some(TrustDecision::Declined) => {}
            Some(TrustDecision::Trusted) => {
                if let Some(st) = self.view2.git.cache.get(&key) {
                    self.view2.git.dir_badges =
                        badges_in_dir(st, &root, std::path::Path::new(&self.model.path));
                }
                if force_refresh || !self.view2.git.cache.contains_key(&key) {
                    self.spawn_git_status(root);
                }
            }
        }
    }

    pub(super) fn spawn_git_status(&mut self, root: PathBuf) {
        let key = repo_key(&root);
        self.view2.git.cancel_in_flight();
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        self.view2.git.in_flight = Some((key.clone(), cancel));
        let tx = self.view2.git.tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let outcome = query_repo_status(&root, Duration::from_millis(GIT_TIMEOUT_MS), &c2);
            let _ = tx.send(GitMsg {
                repo_key: key,
                outcome,
            });
            // SAFETY: Wakes main window from background Git worker thread.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_GIT_READY,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }

    pub(super) fn on_git_ready(&mut self) -> Result<()> {
        let mut changed = false;
        let cur_key = self.view2.git.current_repo.as_deref().map(repo_key);
        while let Ok(msg) = self.view2.git.rx.try_recv() {
            if matches!(self.view2.git.in_flight, Some((ref k, _)) if *k == msg.repo_key) {
                self.view2.git.in_flight = None;
            }
            match msg.outcome {
                GitRunOutcome::Ok(st) => {
                    self.view2.git.cache.insert(msg.repo_key.clone(), st);
                    changed = true;
                }
                GitRunOutcome::TimedOut => {
                    self.view2.git.timed_out.insert(msg.repo_key.clone());
                    self.view2.git.cache.remove(&msg.repo_key);
                    self.view2.git.dir_badges.clear();
                    self.flash =
                        Some(ts("Git status timed out and was disabled for this repo").to_owned());
                    self.dirty_status = true;
                    changed = true;
                }
                GitRunOutcome::NotGitOrUnavailable | GitRunOutcome::Failed(_) => {}
            }
        }
        if changed {
            if let (Some(root), Some(k)) =
                (self.view2.git.current_repo.as_ref(), cur_key.as_deref())
            {
                if let Some(st) = self.view2.git.cache.get(k) {
                    self.view2.git.dir_badges =
                        badges_in_dir(st, root, std::path::Path::new(&self.model.path));
                }
            }
            self.dirty_list = true;
            self.dirty_status = true;
            self.request_frame();
        }
        Ok(())
    }

    pub(super) fn schedule_git_watch_refresh(&mut self) {
        let Some(root) = self.view2.git.current_repo.clone() else {
            return;
        };
        if !crate::display::opts().git_status
            || self.view2.git.trust.get(&root) != Some(TrustDecision::Trusted)
            || self.view2.git.timed_out.contains(&repo_key(&root))
        {
            return;
        }
        self.view2.git.debounce_repo = Some(root);
        // SAFETY: Debounce timer on main HWND so burst writes trigger one git refresh.
        unsafe { SetTimer(Some(self.hwnd), GIT_DEBOUNCE_TIMER, GIT_DEBOUNCE_MS, None) };
    }

    pub(super) fn on_git_debounce_timer(&mut self) {
        // SAFETY: Cancels one-shot Git debounce timer cleanly.
        let _ = unsafe { KillTimer(Some(self.hwnd), GIT_DEBOUNCE_TIMER) };
        if let Some(root) = self.view2.git.debounce_repo.take() {
            if self.view2.git.current_repo.as_deref() == Some(root.as_path()) {
                self.spawn_git_status(root);
            }
        }
    }

    pub(super) fn decide_git_trust(&mut self, allow: bool) -> Result<()> {
        let Some(root) = self.view2.git.prompt_repo.take() else {
            return Ok(());
        };
        self.view2.git.prompt_hot = None;
        self.view2.git.trust.set(
            &root,
            if allow {
                TrustDecision::Trusted
            } else {
                TrustDecision::Declined
            },
        );
        self.view2.git.save_trust();
        if allow {
            self.spawn_git_status(root);
        }
        self.dirty_chrome = true;
        self.dirty_status = true;
        self.request_frame_ok()
    }

    pub(super) fn git_status_summary(&self) -> Option<String> {
        if !crate::display::opts().git_status {
            return None;
        }
        let root = self.view2.git.current_repo.as_ref()?;
        let key = repo_key(root);
        if self.view2.git.timed_out.contains(&key) {
            return Some(ts("Git: paused (large repo)").to_owned());
        }
        let st = self.view2.git.cache.get(&key)?;
        let mut s = format!(
            "\u{E943} {}",
            if st.branch.is_empty() {
                "HEAD"
            } else {
                &st.branch
            }
        );
        if st.ahead > 0 || st.behind > 0 {
            s.push_str(&format!(" \u{2191}{} \u{2193}{}", st.ahead, st.behind));
        }
        if st.changed_count > 0 {
            s.push_str(&format!(" \u{2022} {}", st.changed_count));
        }
        Some(s)
    }
}
