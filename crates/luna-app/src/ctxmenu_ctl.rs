//! Context menu controller: opening Luna's menu, hover/keys/clicks while it is open and
//! running the chosen command.

use super::*;
use crate::ctxmenu::{self, Act, Context, Entry};
use luna_core::clipboard;

pub(super) struct MenuState {
    items: Vec<Entry>,
    /// Top-left in client pixels.
    x: f32,
    y: f32,
    hot: Option<usize>,
    names: Vec<String>,
    /// Where it opened, for "Show more options".
    at: POINT,
    on_items: bool,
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
        let pinned = self
            .prefs
            .pins
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&target));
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
            ctxmenu::entries(&Context {
                items: names.len(),
                zip: ext == "zip",
                image: luna_core::shellx::is_wallpaper_ext(&ext),
                folder,
                pinned,
                can_paste: names.is_empty() && clipboard::get_files(self.hwnd).is_some(),
                background: names.is_empty(),
            })
        };
        let mut client = at;
        // SAFETY: Converting a screen point for our own window.
        let _ = unsafe { ScreenToClient(self.hwnd, &raw mut client) };
        let s = self.scene.scale;
        let (w, h) = ctxmenu::size(&items, s);
        let (x, y) = ctxmenu::place(
            client.x as f32,
            client.y as f32,
            w,
            h,
            self.scene.width as f32,
            self.scene.height as f32,
        );
        self.menu = Some(MenuState {
            items,
            x,
            y,
            hot: None,
            names,
            at,
            on_items,
        });
        self.paint_menu()?;
        self.render()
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
        let (w, h) = ctxmenu::size(&m.items, s);
        let at = Some((m.x, m.y, w.ceil() as u32, h.ceil() as u32));
        let (items, hot) = (m.items.clone(), m.hot);
        let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
            ctxmenu::paint(p, &items, hot, w, h);
        };
        self.scene.paint_popup(&self.gpu, &self.fonts, at, &paint)
    }

    fn menu_hit(&self, x: f32, y: f32) -> Option<usize> {
        let m = self.menu.as_ref()?;
        ctxmenu::hit(&m.items, self.scene.scale, x - m.x, y - m.y)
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
                self.render()?;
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
                    let (w, h) = ctxmenu::size(&m.items, self.scene.scale);
                    x >= m.x && x < m.x + w && y >= m.y && y < m.y + h
                });
                if !inside {
                    self.close_menu()?;
                    self.render()?;
                }
            }
        }
        Ok(true)
    }

    /// Keys while open (all swallowed). `None` when no menu is open.
    pub(super) fn menu_key(&mut self, vk: VIRTUAL_KEY) -> Option<Result<bool>> {
        let m = self.menu.as_mut()?;
        let r = match vk {
            VK_ESCAPE => self.close_menu().and_then(|()| self.render()),
            VK_UP | VK_DOWN => {
                m.hot = ctxmenu::step(&m.items, m.hot, vk == VK_DOWN);
                self.paint_menu().and_then(|()| self.render())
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
        self.render()?;
        let Some(Some(act)) = m.items.get(i).copied() else {
            return self.render();
        };
        let names = m.names;
        match act {
            Act::Open => self.open_selected(),
            Act::OpenWith | Act::Compress | Act::Extract | Act::Share | Act::Wallpaper => {
                self.file_command(act, &names);
            }
            Act::OpenNewTab => {
                if let Some(n) = names.first() {
                    let target = path::join(&self.model.path, n);
                    self.new_tab(target, false)?;
                }
            }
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
            Act::CopyName => self.on_menu_extra(extras_ctl::COPY_NAME_CMD, &names),
            Act::Pin | Act::Unpin => self.on_menu_extra(extras_ctl::PIN_CMD, &names),
            Act::NewFolder => self.create_folder(),
            Act::Refresh => self.press(Button::Refresh),
            Act::Properties => self.show_properties()?,
            Act::More => self.context_menu(m.at, m.on_items, false),
        }
        self.dirty_chrome = true;
        self.render()
    }
}
