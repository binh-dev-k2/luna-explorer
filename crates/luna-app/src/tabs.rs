//! Tabs: each tab owns its folder model, history, selection, view mode and scroll offset.
//! The active tab's state lives in the `App` fields; inactive tabs are parked in `tabs`.

use super::*;
use crate::tabstrip::{TabHit, TabsView};

/// State parked while a tab is in the background.
pub(super) struct TabState {
    model: DirModel,
    history: History,
    sel: Selection,
    view: crate::layout::View,
    offset: f32,
    /// Selected names to re-select when a background refresh completes.
    pending: Option<Vec<String>>,
}

impl TabState {
    /// Applies listing results that arrived while parked. Returns `true` when entries changed.
    pub(super) fn drain(&mut self) -> bool {
        let was_busy = self.model.is_busy();
        let changed = self.model.drain();
        if changed && was_busy && !self.model.is_busy() {
            self.sel.reset(self.model.entries.len());
            for name in self.pending.take().unwrap_or_default() {
                let hit = self
                    .model
                    .entries
                    .iter()
                    .position(|e| e.name.eq_ignore_ascii_case(&name));
                if let Some(i) = hit {
                    self.sel.toggle(i);
                }
            }
        }
        changed
    }

    /// Re-lists this parked pane in the background, keeping its selection by name.
    pub(super) fn refresh(&mut self, notify: impl Fn() + Send + 'static) {
        let names = self
            .sel
            .indices()
            .into_iter()
            .filter_map(|i| self.model.entries.get(i))
            .map(|e| e.name.clone())
            .collect();
        self.pending = Some(names);
        self.model.refresh(notify);
    }

    pub(super) fn path(&self) -> &str {
        &self.model.path
    }

    /// A new pane/tab state around an already opened model.
    pub(super) fn fresh(model: DirModel, view: crate::layout::View) -> Self {
        Self {
            model,
            history: History::default(),
            sel: Selection::default(),
            view,
            offset: 0.0,
            pending: None,
        }
    }
}

/// Closed tabs remembered for Ctrl+Shift+T.
const CLOSED_LIMIT: usize = 20;

impl App {
    pub(super) fn park_current(&mut self) -> TabState {
        TabState {
            model: std::mem::replace(&mut self.model, DirModel::new()),
            history: std::mem::take(&mut self.history),
            sel: std::mem::take(&mut self.sel),
            view: self.view,
            offset: self.vp.offset,
            pending: self.restore.take().map(|r| r.names),
        }
    }

    pub(super) fn activate(&mut self, state: TabState) -> Result<()> {
        self.model = state.model;
        self.history = state.history;
        self.sel = state.sel;
        self.view = state.view;
        // Results that arrived while the tab was in the background.
        self.model.drain();
        self.hover = None;
        self.search_active = false;
        self.flash = None;
        // A background refresh started while parked re-selects by name when it lands.
        self.restore = state.pending.map(|names| Restore {
            offset: state.offset,
            names,
            focus: None,
            reveal: false,
        });
        self.preview_for = None;
        self.preview = luna_core::preview::Preview::None;
        self.view2.dirsize.cancel_all();
        self.view2.miller.clear();
        self.apply_preview_layout()?;
        self.after_entries_ready();
        self.rebuild_sidebar();
        self.vp.row_h = self.row_height();
        self.vp.count = self.virtual_rows();
        self.vp.jump_to(state.offset);
        self.dirty_list = true;
        self.dirty_chrome = true;
        if self.is_recycle() {
            self.open_recycle(false);
        } else if let Some(tag_id) = self
            .model
            .path
            .strip_prefix(luna_core::tags::TAG_PREFIX)
            .map(str::to_owned)
        {
            self.open_tag_view(&tag_id);
        }
        self.update_preview();
        Ok(())
    }

    /// Notifier that wakes the UI when any tab's listing has results.
    pub(super) fn listing_notify(&self) -> impl Fn() + Send + 'static {
        let hwnd = self.hwnd.0 as usize;
        move || {
            // SAFETY: Posting to our window from a worker; a destroyed window just drops it.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_LISTING,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    }

    /// Opens `path` in a new tab, in front (`activate`) or in the background.
    pub(super) fn new_tab(&mut self, path: String, activate: bool) -> Result<()> {
        if activate {
            let parked = self.park_current();
            self.tabs[self.active_tab] = Some(parked);
            self.tabs.push(None);
            self.active_tab = self.tabs.len() - 1;
            self.activate(TabState {
                model: DirModel::new(),
                history: History::default(),
                sel: Selection::default(),
                view: self.view,
                offset: 0.0,
                pending: None,
            })?;
            self.navigate(path, false);
        } else {
            let mut model = DirModel::new();
            if path == HOME {
                model.show_home(HOME);
            } else if path == crate::recycle::RECYCLE_BIN {
                model.show_virtual(&path, LoadState::Loading);
            } else {
                model.open(path, self.listing_notify());
            }
            self.tabs.push(Some(TabState {
                model,
                history: History::default(),
                sel: Selection::default(),
                view: self.view,
                offset: 0.0,
                pending: None,
            }));
            self.flash = Some("Opened in new tab".to_owned());
        }
        self.dirty_chrome = true;
        Ok(())
    }

    pub(super) fn switch_tab(&mut self, i: usize) -> Result<()> {
        if i == self.active_tab || i >= self.tabs.len() {
            return Ok(());
        }
        let parked = self.park_current();
        self.tabs[self.active_tab] = Some(parked);
        let target = self.tabs[i].take();
        self.active_tab = i;
        match target {
            Some(state) => self.activate(state),
            None => Ok(()),
        }
    }

    /// Closes tab `i` (the last tab stays open).
    pub(super) fn close_tab(&mut self, i: usize) -> Result<()> {
        if self.tabs.len() <= 1 || i >= self.tabs.len() {
            return Ok(());
        }
        let closed_path = if i == self.active_tab {
            self.model.path.clone()
        } else {
            self.tabs[i]
                .as_ref()
                .map(|t| t.model.path.clone())
                .unwrap_or_default()
        };
        self.closed.push(closed_path);
        if self.closed.len() > CLOSED_LIMIT {
            self.closed.remove(0);
        }
        if i == self.active_tab {
            self.tabs.remove(i);
            let next = i.min(self.tabs.len() - 1);
            self.active_tab = next;
            if let Some(state) = self.tabs[next].take() {
                self.activate(state)?;
            }
        } else {
            self.tabs.remove(i);
            if i < self.active_tab {
                self.active_tab -= 1;
            }
            self.dirty_chrome = true;
        }
        Ok(())
    }

    pub(super) fn reopen_closed_tab(&mut self) -> Result<()> {
        match self.closed.pop() {
            Some(path) => self.new_tab(path, true),
            None => Ok(()),
        }
    }

    /// Ctrl+Tab / Ctrl+Shift+Tab.
    pub(super) fn cycle_tab(&mut self, backwards: bool) -> Result<()> {
        let n = self.tabs.len();
        let next = if backwards {
            (self.active_tab + n - 1) % n
        } else {
            (self.active_tab + 1) % n
        };
        self.switch_tab(next)
    }

    pub(super) fn on_tab_hit(&mut self, hit: TabHit) -> Result<()> {
        match hit {
            TabHit::Tab(i) => self.switch_tab(i),
            TabHit::Close(i) => self.close_tab(i),
            TabHit::New => self.new_tab(HOME.to_owned(), true),
        }
    }

    /// Folder shown by tab `i`.
    pub(super) fn tab_path(&self, i: usize) -> String {
        if i == self.active_tab {
            self.model.path.clone()
        } else {
            self.tabs
                .get(i)
                .and_then(|t| t.as_ref())
                .map_or_else(|| HOME.to_owned(), |t| t.model.path.clone())
        }
    }

    /// Titles and Home flags for the strip.
    pub(super) fn tab_titles(&self) -> (Vec<String>, Vec<bool>) {
        let mut titles = Vec::with_capacity(self.tabs.len());
        let mut homes = Vec::with_capacity(self.tabs.len());
        for (i, slot) in self.tabs.iter().enumerate() {
            let p = if i == self.active_tab {
                self.model.path.as_str()
            } else {
                slot.as_ref().map_or("", |t| t.model.path.as_str())
            };
            homes.push(p == HOME);
            let title = if p == HOME {
                "Home".to_owned()
            } else if p == crate::recycle::RECYCLE_BIN {
                crate::i18n::ts("Recycle Bin").to_owned()
            } else {
                path::segments(p)
                    .last()
                    .map_or_else(|| p.to_owned(), |(l, _)| l.clone())
            };
            titles.push(title);
        }
        (titles, homes)
    }

    pub(super) fn paint_tabs(&mut self) -> Result<()> {
        let (titles, home) = self.tab_titles();
        let view = TabsView {
            titles: &titles,
            home: &home,
            active: self.active_tab,
            hot: self.tab_hot,
            caption_hot: self.titlebar.hot,
            caption_pressed: self.titlebar.pressed,
            maximized: crate::app::titlebar::is_maximized(self.hwnd),
            window_active: self.titlebar.active,
        };
        self.scene.paint_tabs(&self.gpu, &self.fonts, &view)
    }

    /// Tab shortcuts: Ctrl+T, Ctrl+Shift+T, Ctrl+W, Ctrl+(Shift+)Tab, Ctrl+1..9.
    pub(super) fn tab_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool) -> Option<Result<bool>> {
        if !ctrl {
            return None;
        }
        // SAFETY: Reads the keyboard state of this thread.
        let shift = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
        let result = match vk {
            _ if vk.0 == u16::from(b'T') && shift => self.reopen_closed_tab(),
            _ if vk.0 == u16::from(b'T') => self.new_tab(HOME.to_owned(), true),
            _ if vk.0 == u16::from(b'W') => self.close_tab(self.active_tab),
            _ if vk.0 == u16::from(b'N') && !shift => self.new_window(),
            VK_TAB => self.cycle_tab(shift),
            _ if !shift && (u16::from(b'1')..=u16::from(b'9')).contains(&vk.0) => {
                let n = usize::from(vk.0 - u16::from(b'1'));
                let target = if vk.0 == u16::from(b'9') {
                    self.tabs.len() - 1
                } else {
                    n
                };
                self.switch_tab(target)
            }
            _ => return None,
        };
        Some(result.and_then(|()| self.render()).map(|()| true))
    }

    /// Middle click: close a tab, or open a folder row in a background tab.
    pub(super) fn on_middle_click(&mut self, x: f32, y: f32) -> Result<()> {
        match self.hit(x, y) {
            Hit::Tab(crate::tabstrip::TabHit::Tab(i) | crate::tabstrip::TabHit::Close(i)) => {
                self.close_tab(i)?
            }
            Hit::List if !self.is_recycle() => {
                let row = self.item_at(x, y - self.scene.list_top() as f32);
                if let Some(e) = row
                    .and_then(|i| self.model.entries.get(i))
                    .filter(|e| e.is_dir)
                {
                    let target = path::join(&self.model.path, &e.name);
                    self.new_tab(target, false)?;
                }
            }
            _ => return Ok(()),
        }
        self.render()
    }
}
