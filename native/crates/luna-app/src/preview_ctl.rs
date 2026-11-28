//! Preview pane control: open/close, follow the selection, load content off the UI thread.

use super::*;
use crate::preview_pane::{PaneInfo, DECODE_PX};
use luna_core::preview::{kind_of, Kind, Preview};
use luna_core::FileEntry;

impl App {
    /// Space / Alt+P / status-bar button.
    pub(super) fn toggle_preview(&mut self) -> Result<()> {
        self.preview_open = !self.preview_open;
        self.preview_for = None;
        self.apply_preview_layout()?;
        self.update_preview();
        Ok(())
    }

    /// Re-lays out the content area for the pane (hidden on Home).
    pub(super) fn apply_preview_layout(&mut self) -> Result<()> {
        let open = self.preview_open && !self.is_home();
        if self.scene.preview_open == open {
            return Ok(());
        }
        self.scene.preview_open = open;
        let (w, h, s) = (self.scene.width, self.scene.height, self.scene.scale);
        self.scene.layout(w, h, s)?;
        self.vp.height = self.scene.list_height();
        self.rebuild_sidebar();
        self.dirty_list = true;
        self.dirty_chrome = true;
        Ok(())
    }

    /// Entry the pane should describe: the single selection, else the focused row.
    fn preview_target(&self) -> Option<&FileEntry> {
        self.sel
            .single()
            .or(self.sel.focus)
            .and_then(|i| self.model.entries.get(i))
    }

    /// Starts loading the target if it changed. Details show immediately; media arrives later.
    pub(super) fn update_preview(&mut self) {
        if !self.scene.preview_open {
            return;
        }
        let target = self.preview_target().cloned();
        let path = target
            .as_ref()
            .map(|e| path::join(&self.model.path, &e.name));
        if path == self.preview_for {
            return;
        }
        self.preview_for = path.clone();
        self.preview = Preview::None;
        self.preview_gen += 1;
        self.dirty_preview = true;
        let (Some(e), Some(path)) = (target, path) else {
            return;
        };
        let ext = e.ext();
        if e.is_dir || kind_of(&ext) == Kind::Other {
            return;
        }
        let (tx, gen, hwnd) = (
            self.preview_tx.clone(),
            self.preview_gen,
            self.hwnd.0 as usize,
        );
        std::thread::spawn(move || {
            // SAFETY: The worker owns its COM apartment for WIC decoding.
            let _ = unsafe {
                windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                )
            };
            // A closed receiver only means the window is gone.
            let _ = tx.send((gen, luna_core::preview::load(&path, &ext, DECODE_PX)));
            // SAFETY: Posting to our window from a worker thread.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_PREVIEW,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }

    /// Applies a finished load if it is still the current request.
    pub(super) fn on_preview_loaded(&mut self) {
        while let Ok((gen, data)) = self.preview_rx.try_recv() {
            if gen == self.preview_gen {
                self.preview = data;
                self.dirty_preview = true;
            }
        }
    }

    pub(super) fn paint_preview(&mut self) -> Result<()> {
        if !self.scene.preview_open {
            return Ok(());
        }
        let entry = self.preview_target();
        let info = PaneInfo {
            entry,
            preview: &self.preview,
        };
        self.scene
            .paint_preview(&self.gpu, &self.fonts, &self.icons, &info)
    }
}
