//! Context menu controller: opening Luna's menu, hover/keys/clicks while it is open and
//! running the chosen command.

use super::*;
use crate::ctxmenu::{self, Act, Context, Entry};
use crate::popup_menu::{self, CustomEntry};
use luna_core::clipboard;

#[derive(Clone, Debug)]
pub(super) enum CustomAction {
    Columns,
    SearchScope,
    SidebarRecycle {
        path: String,
    },
    SidebarNetwork,
    SidebarHome {
        path: String,
    },
    SidebarTag {
        path: String,
        tag_id: String,
        client_y: f32,
    },
    SidebarFolder {
        path: String,
    },
    SidebarPin {
        path: String,
        pos: usize,
    },
    SidebarFavorite {
        path: String,
    },
    TagsHeading {
        client_y: f32,
    },
}

enum MenuKind {
    Files {
        items: Vec<Entry>,
        names: Vec<String>,
        at: POINT,
        on_items: bool,
    },
    Custom {
        items: Vec<CustomEntry>,
        action: CustomAction,
    },
}

pub(super) struct MenuState {
    kind: MenuKind,
    /// Top-left in client pixels.
    x: f32,
    y: f32,
    hot: Option<usize>,
}

fn menu_size(kind: &MenuKind, s: f32) -> (f32, f32) {
    match kind {
        MenuKind::Files { items, .. } => ctxmenu::size(items, s),
        MenuKind::Custom { items, .. } => popup_menu::size(items, s),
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
            ctxmenu::entries(&Context {
                items: names.len(),
                zip: ext == "zip",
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
                mtp: self.is_mtp_view(),
                shell_extensions: opts.shell_extensions,
                quick_actions: opts.menu_quick_actions,
            })
        };
        let kind = MenuKind::Files {
            items,
            names,
            at,
            on_items,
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

    fn place_menu(&mut self, at: POINT, kind: MenuKind) -> Result<()> {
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
        self.menu = Some(MenuState {
            kind,
            x,
            y,
            hot: None,
        });
        self.paint_menu()?;
        self.request_frame_ok()
    }

    fn close_menu(&mut self) -> Result<()> {
        if self.menu.take().is_some() {
            self.paint_menu()?;
        }
        Ok(())
    }

    fn paint_menu(&mut self) -> Result<()> {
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
            MenuKind::Files { items, .. } => {
                let items = items.clone();
                let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
                    ctxmenu::paint(p, &items, hot, w, h);
                };
                self.scene.paint_popup(&self.gpu, &self.fonts, at, &paint)
            }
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
        }
    }

    /// Mouse move while open: hover highlight. Returns `false` when no menu is open.
    pub(super) fn menu_hover(&mut self, x: f32, y: f32) -> Result<bool> {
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
        let m = self.menu.as_mut()?;
        let r = match vk {
            VK_ESCAPE => self.close_menu().and_then(|()| self.request_frame_ok()),
            VK_UP | VK_DOWN => {
                let down = vk == VK_DOWN;
                m.hot = match &m.kind {
                    MenuKind::Files { items, .. } => ctxmenu::step(items, m.hot, down),
                    MenuKind::Custom { items, .. } => popup_menu::step(items, m.hot, down),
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

    fn run_menu_entry(&mut self, i: usize) -> Result<()> {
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
        }
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    fn run_file_act(
        &mut self,
        act: Act,
        names: &[String],
        at: POINT,
        on_items: bool,
    ) -> Result<()> {
        match act {
            Act::Open => self.open_selected(),
            Act::OpenWith
            | Act::RunAsAdmin
            | Act::Compress
            | Act::Extract
            | Act::Share
            | Act::Wallpaper => {
                self.file_command(act, names);
            }
            Act::OpenNewTab => {
                if let Some(full) =
                    self.entry_full_path(self.sel.single().or(self.sel.focus).unwrap_or(usize::MAX))
                {
                    let is_dir = self
                        .sel
                        .single()
                        .or(self.sel.focus)
                        .and_then(|i| self.model.entries.get(i))
                        .is_some_and(|e| e.is_dir);
                    let target = if is_dir {
                        full
                    } else {
                        path::parent(&full).unwrap_or(full)
                    };
                    self.new_tab(target, false)?;
                } else if let Some(n) = names.first() {
                    let target = path::join(&self.model.path, n);
                    self.new_tab(target, false)?;
                }
            }
            Act::OpenContaining => self.open_containing_selected(),
            Act::HideResult => self.hide_selected_results(),
            Act::CopyAllPaths => self.copy_search_paths(),
            Act::ExportResults => self.export_search_results(),
            Act::Terminal => self.terminal_here()?,
            Act::Cut => self.copy_selected(true),
            Act::Copy => self.copy_selected(false),
            Act::Paste => self.paste(),
            Act::Rename => self.start_rename()?,
            Act::Delete => self.delete_selected(false),
            Act::Restore => self.restore_recycle_selected(),
            Act::DeletePermanent => self.delete_recycle_selected(),
            Act::EmptyRecycleBin => self.empty_recycle_bin(),
            Act::CopyPath if names.is_empty() => {
                let text = self.model.path.clone();
                self.flash = Some(match clipboard::set_text(self.hwnd, &text) {
                    Ok(()) => "Path copied".to_owned(),
                    Err(e) => e.to_string(),
                });
            }
            Act::CopyPath => self.copy_paths(),
            Act::CopyName => self.on_menu_extra(extras_ctl::COPY_NAME_CMD, names),
            Act::Pin | Act::Unpin => self.on_menu_extra(extras_ctl::PIN_CMD, names),
            Act::Favorite | Act::Unfavorite => {
                let t = match names {
                    [one] => path::join(&self.model.path, one),
                    _ => self.model.path.clone(),
                };
                self.toggle_favorite(&t);
            }
            Act::NewFolder => self.create_folder(),
            Act::NewFile => self.create_file(),
            Act::NewFolderWithSelection => self.create_folder_with_selection(),
            Act::Refresh => self.press(Button::Refresh),
            Act::Properties => self.show_properties()?,
            Act::More => self.context_menu(at, on_items, false),
        }
        Ok(())
    }
}
