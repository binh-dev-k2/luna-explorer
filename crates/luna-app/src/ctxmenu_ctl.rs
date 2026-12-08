//! Context menu controller: opening Luna's menu, hover/keys/clicks while it is open and
//! running the chosen command.

use super::*;
use crate::ctxmenu::{self, Context, Entry};
pub(super) use crate::popup_menu::CustomAction;
use crate::popup_menu::{self, CustomEntry};
use luna_core::clipboard;

pub(super) enum MenuKind {
    Files {
        items: Vec<Entry>,
        names: Vec<String>,
        at: POINT,
        on_items: bool,
        base_x: f32,
        base_y: f32,
        sub: Option<Box<crate::app::ctxmenu_sub::FileSub>>,
    },
    Custom {
        items: Vec<CustomEntry>,
        action: CustomAction,
    },
    Super(Box<crate::app::super_menu::SuperMenuState>),
}

pub(super) struct MenuState {
    pub(super) kind: MenuKind,
    /// Top-left in client pixels.
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) hot: Option<usize>,
    pub(super) hover_pt: Option<(f32, f32)>,
}

fn menu_size(kind: &MenuKind, s: f32) -> (f32, f32) {
    match kind {
        MenuKind::Files { items, .. } => ctxmenu::size(items, s),
        MenuKind::Custom { items, .. } => popup_menu::size(items, s),
        MenuKind::Super(st) => st.total_size(),
    }
}

impl App {
    /// Opens Luna's menu at screen point `at` for the selection (or the folder background).
    pub(super) fn open_menu(&mut self, at: POINT, on_items: bool) -> Result<()> {
        if self.is_home() {
            return Ok(());
        }
        self.end_edit()?;
        let names = if on_items {
            self.selected_names()
        } else {
            Vec::new()
        };
        let folder = names.len() == 1
            && self
                .model
                .entries
                .iter()
                .any(|e| e.name == names[0] && e.is_dir);
        let target = match names.as_slice() {
            [one] if folder => path::join(&self.model.path, one),
            _ => self.model.path.clone(),
        };
        let fav_target = match names.as_slice() {
            [one] => path::join(&self.model.path, one),
            _ => self.model.path.clone(),
        };
        let pinned = self
            .prefs
            .pins
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&target));
        let favorited = self.is_favorited(&fav_target);
        let ext = match names.as_slice() {
            [one] if !folder => std::path::Path::new(one)
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default(),
            _ => String::new(),
        };
        let items = if self.is_recycle() {
            ctxmenu::recycle_entries(on_items && !names.is_empty())
        } else {
            let opts = crate::display::opts();
            let pin_names = if names.is_empty() {
                Vec::new()
            } else {
                vec![names[0].clone()]
            };
            let can_pin_start = !self.is_mtp_view()
                && !self.model.path.is_empty()
                && (folder || matches!(ext.as_str(), "exe" | "lnk"))
                && !pin_names.is_empty()
                && luna_core::shellx::can_pin_to_start(self.hwnd, &self.model.path, &pin_names);
            let has_tortoise = luna_core::tortoise_git::detect_exe().is_some();
            ctxmenu::entries(&Context {
                items: names.len(),
                zip: luna_core::archive::is_archive_ext(&ext),
                image: luna_core::shellx::is_wallpaper_ext(&ext),
                executable: ctxmenu::is_executable_ext(&ext),
                folder,
                pinned,
                favorited,
                can_paste: names.is_empty()
                    && (clipboard::get_files(self.hwnd).is_some()
                        || (!self.is_mtp_view() && self.mtp.clipboard.is_some())),
                background: names.is_empty(),
                searching: self.model.searching.is_some(),
                tag_view: self.is_tag_view(),
                mtp: self.is_mtp_view(),
                shell_extensions: opts.shell_extensions,
                quick_actions: opts.menu_quick_actions,
                multi_side_pages: self.view2.pages.pages.len() > 1,
                can_pin_start,
                has_tortoise,
            })
        };
        let kind = MenuKind::Files {
            items,
            names,
            at,
            on_items,
            base_x: 0.0,
            base_y: 0.0,
            sub: None,
        };
        self.place_menu(at, kind)
    }

    /// Opens a themed popup menu for custom non-file commands (sidebar items, Tags, columns).
    pub(super) fn open_custom_menu(
        &mut self,
        at: POINT,
        items: Vec<CustomEntry>,
        action: CustomAction,
    ) -> Result<()> {
        self.end_edit()?;
        self.place_menu(at, MenuKind::Custom { items, action })
    }

    fn place_menu(&mut self, at: POINT, mut kind: MenuKind) -> Result<()> {
        if self.view2.filter.take().is_some() {
            self.dirty_header = true;
        }
        let mut client = at;
        // SAFETY: Converting a screen point for our own window.
        let _ = unsafe { ScreenToClient(self.hwnd, &raw mut client) };
        let s = self.scene.scale;
        let (w, h) = menu_size(&kind, s);
        let (x, y) = ctxmenu::place(
            client.x as f32,
            client.y as f32,
            w,
            h,
            self.scene.width as f32,
            self.scene.height as f32,
        );
        if let MenuKind::Files {
            ref mut base_x,
            ref mut base_y,
            ..
        } = kind
        {
            *base_x = x;
            *base_y = y;
        }
        self.menu = Some(MenuState {
            kind,
            x,
            y,
            hot: None,
            hover_pt: None,
        });
        self.paint_menu()?;
        self.request_frame_ok()
    }

    pub(super) fn close_menu(&mut self) -> Result<()> {
        if self.menu.take().is_some() {
            self.paint_menu()?;
        }
        Ok(())
    }

    pub(super) fn paint_menu(&mut self) -> Result<()> {
        let s = self.scene.scale;
        let Some(m) = &self.menu else {
            return self
                .scene
                .paint_popup(&self.gpu, &self.fonts, None, &|_, _, _| {});
        };
        let (w, h) = menu_size(&m.kind, s);
        let at = Some((m.x, m.y, w.ceil() as u32, h.ceil() as u32));
        let hot = m.hot;
        match &m.kind {
            MenuKind::Super(st) => self.paint_super_menu(st),
            MenuKind::Files { .. } => self.paint_files_menu(),
            MenuKind::Custom { items, .. } => {
                let items = items.clone();
                let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
                    popup_menu::paint(p, &items, hot, w, h);
                };
                self.scene.paint_popup(&self.gpu, &self.fonts, at, &paint)
            }
        }
    }

    fn menu_hit(&self, x: f32, y: f32) -> Option<usize> {
        let m = self.menu.as_ref()?;
        let (rx, ry) = (x - m.x, y - m.y);
        match &m.kind {
            MenuKind::Files { items, .. } => ctxmenu::hit(items, self.scene.scale, rx, ry),
            MenuKind::Custom { items, .. } => popup_menu::hit(items, self.scene.scale, rx, ry),
            MenuKind::Super(_) => None,
        }
    }

    /// Mouse move while open: hover highlight. Returns `false` when no menu is open.
    pub(super) fn menu_hover(&mut self, x: f32, y: f32) -> Result<bool> {
        if matches!(
            self.menu.as_ref().map(|m| &m.kind),
            Some(MenuKind::Super(_))
        ) {
            return self.super_menu_hover(x, y);
        }
        if matches!(
            self.menu.as_ref().map(|m| &m.kind),
            Some(MenuKind::Files { .. })
        ) {
            return self.files_menu_hover(x, y);
        }
        if self.menu.is_none() {
            return Ok(false);
        }
        let hot = self.menu_hit(x, y);
        if let Some(m) = self.menu.as_mut() {
            if m.hot != hot {
                m.hot = hot;
                self.paint_menu()?;
                self.request_frame();
            }
        }
        Ok(true)
    }

    /// Click while open: runs the entry under the pointer, or closes when outside.
    /// Returns `false` when no menu is open.
    pub(super) fn menu_click(&mut self, x: f32, y: f32) -> Result<bool> {
        if matches!(
            self.menu.as_ref().map(|m| &m.kind),
            Some(MenuKind::Super(_))
        ) {
            return self.super_menu_click(x, y);
        }
        if matches!(
            self.menu.as_ref().map(|m| &m.kind),
            Some(MenuKind::Files { .. })
        ) {
            return self.files_menu_click(x, y);
        }
        if self.menu.is_none() {
            return Ok(false);
        }
        match self.menu_hit(x, y) {
            Some(i) => self.run_menu_entry(i)?,
            None => {
                // Separators and padding keep the menu open; outside closes it.
                let inside = self.menu.as_ref().is_some_and(|m| {
                    let (w, h) = menu_size(&m.kind, self.scene.scale);
                    x >= m.x && x < m.x + w && y >= m.y && y < m.y + h
                });
                if !inside {
                    self.close_menu()?;
                    self.request_frame();
                }
            }
        }
        Ok(true)
    }

    /// Keys while open (all swallowed). `None` when no menu is open.
    pub(super) fn menu_key(&mut self, vk: VIRTUAL_KEY) -> Option<Result<bool>> {
        if matches!(
            self.menu.as_ref().map(|m| &m.kind),
            Some(MenuKind::Super(_))
        ) {
            return Some(self.super_menu_key(vk));
        }
        if matches!(
            self.menu.as_ref().map(|m| &m.kind),
            Some(MenuKind::Files { .. })
        ) {
            return Some(self.files_menu_key(vk));
        }
        let m = self.menu.as_mut()?;
        let r = match vk {
            VK_ESCAPE => self.close_menu().and_then(|()| self.request_frame_ok()),
            VK_UP | VK_DOWN => {
                let down = vk == VK_DOWN;
                m.hot = match &m.kind {
                    MenuKind::Files { items, .. } => ctxmenu::step(items, m.hot, down),
                    MenuKind::Custom { items, .. } => popup_menu::step(items, m.hot, down),
                    MenuKind::Super(_) => None,
                };
                self.paint_menu().and_then(|()| self.request_frame_ok())
            }
            VK_RETURN | VK_SPACE => match m.hot {
                Some(i) => self.run_menu_entry(i),
                None => Ok(()),
            },
            _ => Ok(()),
        };
        Some(r.map(|()| true))
    }

    /// Closes the menu (right-click elsewhere, navigation).
    pub(super) fn dismiss_menu(&mut self) -> Result<()> {
        self.close_menu()
    }

    pub(super) fn run_menu_entry(&mut self, i: usize) -> Result<()> {
        let Some(m) = self.menu.take() else {
            return Ok(());
        };
        // Hide it on screen now: some commands (the shell menu, Properties) run modal loops.
        self.paint_menu()?;
        self.request_frame();
        match m.kind {
            MenuKind::Files {
                items,
                names,
                at,
                on_items,
                ..
            } => {
                let Some(Some(act)) = items.get(i).copied() else {
                    return self.request_frame_ok();
                };
                self.run_file_act(act, &names, at, on_items)?;
            }
            MenuKind::Custom { items, action } => {
                let Some(Some(item)) = items.get(i) else {
                    return self.request_frame_ok();
                };
                if !item.enabled {
                    return Ok(());
                }
                match action {
                    CustomAction::Columns => self.on_column_menu(item.id)?,
                    CustomAction::SearchScope => self.on_search_scope_menu(item.id)?,
                    other => self.on_sidebar_custom_menu(other, item.id)?,
                }
            }
            MenuKind::Super(_) => {}
        }
        self.dirty_chrome = true;
        self.request_frame_ok()
    }
}
