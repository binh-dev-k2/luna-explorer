//! Preview pane control: open/close, follow the selection, load content off the UI thread.

#[path = "preview_ctl_events.rs"]
mod events;

use super::*;
use crate::preview_pane::{PaneInfo, DECODE_PX};
use luna_core::preview::Preview;
use luna_core::FileEntry;

impl App {
    /// Space / Alt+P / status-bar button.
    pub(super) fn toggle_preview(&mut self) -> Result<()> {
        if self.is_columns_view() {
            self.view2.miller.show_preview = !self.view2.miller.show_preview;
            self.preview_close_hot = false;
            self.preview_for = None;
            self.scroll_miller_visible();
            self.update_preview();
            self.dirty_list = true;
            self.dirty_status = true;
            return Ok(());
        }
        self.preview_open = !self.preview_open;
        self.preview_close_hot = false;
        self.preview_for = None;
        self.apply_preview_layout()?;
        self.update_preview();
        Ok(())
    }

    /// Closes the right preview pane (both standalone preview and Miller preview column).
    pub(super) fn close_preview(&mut self) -> Result<()> {
        self.preview_close_hot = false;
        self.preview_for = None;
        self.preview_open = false;
        self.view2.drive.info = None;
        self.view2.drive_hits.clear();
        self.stop_media_player();
        self.preview_ui.focused = false;
        if self.is_columns_view() {
            if self.view2.miller.show_preview {
                self.view2.miller.show_preview = false;
                self.scroll_miller_visible();
                self.dirty_list = true;
                self.dirty_status = true;
            }
            return Ok(());
        }
        self.apply_preview_layout()
    }

    /// Re-lays out the content area for the pane (hidden on Home unless inspecting a Drive, Recycle Bin, and Miller columns).
    pub(super) fn apply_preview_layout(&mut self) -> Result<()> {
        let open = self.preview_open
            && (!self.is_home() || self.view2.drive.info.is_some())
            && !self.is_recycle()
            && !self.is_columns_view();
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

    fn preview_target(&self) -> Option<&FileEntry> {
        self.sel
            .single()
            .or(self.sel.focus)
            .and_then(|i| self.model.entries.get(i))
    }

    fn preview_target_and_path(&self) -> Option<(FileEntry, String)> {
        if self.is_columns_view() {
            return self.miller_preview_target();
        }
        let i = self.sel.single().or(self.sel.focus)?;
        let e = self.model.entries.get(i)?.clone();
        let full = self.entry_full_path(i)?;
        Some((e, full))
    }

    /// Opens preview pane automatically when one file is selected and `auto_preview_pane` is on.
    pub(super) fn sync_auto_preview(&mut self) -> Result<()> {
        if !crate::display::opts().auto_preview_pane
            || self.is_home()
            || self.is_recycle()
            || self.is_columns_view()
        {
            return Ok(());
        }
        let one_file = self.preview_target().is_some_and(|e| !e.is_dir);
        if one_file && !self.preview_open {
            self.preview_open = true;
            self.apply_preview_layout()?;
        }
        Ok(())
    }

    /// Starts loading the target if it changed. Details show immediately; media arrives later.
    pub(super) fn update_preview(&mut self) {
        self.update_preview_inner(false);
    }

    pub(super) fn update_preview_inner(&mut self, force_reload: bool) {
        let miller_preview = self.is_columns_view() && self.view2.miller.show_preview;
        if (!self.scene.preview_open && !miller_preview) || self.is_recycle() || self.is_home() {
            self.stop_media_player();
            return;
        }
        let pair = self.preview_target_and_path();
        let path = pair.as_ref().map(|(_, p)| p.clone());
        if !force_reload && path == self.preview_for {
            return;
        }
        self.preview_for = path.clone();
        self.preview = Preview::None;
        self.stop_media_player();
        self.preview_ui.reset_for_new_file(force_reload);
        self.preview_gen += 1;
        self.dirty_preview = true;
        if self.is_columns_view() {
            self.dirty_list = true;
        }
        let Some((e, path)) = pair else {
            return;
        };
        if let Some(old) = self.preview_cancel.take() {
            old.cancel();
        }
        if e.is_dir {
            self.count_folder(path);
            return;
        }
        let ext = e.ext().to_owned();
        let opts = crate::display::opts();
        if luna_core::motw::is_blocked_internet_pdf(&path, opts.pdf_internet_thumbs) {
            self.preview = Preview::Text(
                "Preview disabled for internet-downloaded PDF. Enable \"Internet PDF thumbnails\" in Files settings to allow."
                    .to_owned(),
            );
            return;
        }
        let (tx, gen, hwnd) = (
            self.preview_tx.clone(),
            self.preview_gen,
            self.hwnd.0 as usize,
        );
        let (pretty, markdown, force_hex) = (
            opts.preview_pretty,
            opts.preview_markdown,
            self.preview_ui.force_hex,
        );
        std::thread::spawn(move || {
            // SAFETY: The worker owns its COM apartment for WIC/shell decoding.
            let init = unsafe {
                windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                )
            };
            // A closed receiver only means the window is gone.
            let _ = tx.send((
                gen,
                luna_core::preview::load_rich(&path, &ext, DECODE_PX, pretty, markdown, force_hex),
            ));
            if init.is_ok() {
                // SAFETY: Balances CoInitializeEx above.
                unsafe { windows::Win32::System::Com::CoUninitialize() };
            }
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

    /// Counts a folder's size in the background, reporting a few times a second.
    fn count_folder(&mut self, path: String) {
        let token = luna_core::CancelToken::default();
        self.preview_cancel = Some(token.clone());
        let (tx, gen, hwnd) = (
            self.preview_tx.clone(),
            self.preview_gen,
            self.hwnd.0 as usize,
        );
        std::thread::spawn(move || {
            let post = || {
                // SAFETY: Posting to our window from a worker thread.
                let _ = unsafe {
                    PostMessageW(
                        Some(HWND(hwnd as *mut c_void)),
                        WM_PREVIEW,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            };
            let folder = |t: luna_core::search::Tally, done| Preview::Folder {
                bytes: t.bytes,
                files: t.files,
                folders: t.folders,
                done,
            };
            let mut last = std::time::Instant::now();
            let result = luna_core::search::folder_size(&path, &token, |t| {
                if last.elapsed() >= Duration::from_millis(250) {
                    last = std::time::Instant::now();
                    // A closed receiver only means the window is gone.
                    let _ = tx.send((gen, folder(t, false)));
                    post();
                }
            });
            if token.is_cancelled() {
                return;
            }
            if let Ok(t) = result {
                let _ = tx.send((gen, folder(t, true)));
                post();
            }
        });
    }

    pub(super) fn stop_media_player(&mut self) {
        if self.media_player.take().is_some() {
            // SAFETY: Stops media frame timer cleanly on our window.
            let _ = unsafe { KillTimer(Some(self.hwnd), crate::preview_media_ctl::MEDIA_TIMER_ID) };
            let _ = self.scene.hide_preview_video();
        }
    }

    /// Applies a finished load or background SHA-256 / ZIP entry update.
    pub(super) fn on_preview_loaded(&mut self) {
        if crate::preview_interact::poll_background(&mut self.preview_ui) {
            self.dirty_preview = true;
        }
        if let Some(ref mut pl) = self.media_player {
            if pl.tick() {
                self.dirty_preview = true;
            }
        }
        while let Ok((gen, data)) = self.preview_rx.try_recv() {
            if gen == self.preview_gen {
                self.stop_media_player();
                let opts = crate::display::opts();
                match &data {
                    Preview::Video { path } => {
                        let pw = (self.scene.preview_w.max(240) as f32 - 32.0 * self.scene.scale)
                            .max(120.0) as u32;
                        let ph = ((pw as f32 * 9.0 / 16.0).clamp(130.0, 300.0)) as u32;
                        self.media_player = crate::preview_media_ctl::MediaPlayer::open(
                            &self.gpu,
                            Some(self.scene.preview_video_visual()),
                            (pw, ph),
                            path,
                            true,
                            opts.preview_mute_video,
                            self.hwnd,
                            WM_PREVIEW,
                        );
                        if self.media_player.is_some() {
                            // SAFETY: 33ms frame poll for GPU swapchain blit without full-window redraw.
                            unsafe {
                                SetTimer(
                                    Some(self.hwnd),
                                    crate::preview_media_ctl::MEDIA_TIMER_ID,
                                    33,
                                    None,
                                )
                            };
                        }
                    }
                    Preview::Audio(meta) => {
                        self.media_player = crate::preview_media_ctl::MediaPlayer::open(
                            &self.gpu,
                            None,
                            (2, 2),
                            &meta.path,
                            false,
                            opts.preview_mute_video,
                            self.hwnd,
                            WM_PREVIEW,
                        );
                        if self.media_player.is_some() {
                            // SAFETY: Polls MediaEngine events & time updates cleanly.
                            unsafe {
                                SetTimer(
                                    Some(self.hwnd),
                                    crate::preview_media_ctl::MEDIA_TIMER_ID,
                                    33,
                                    None,
                                )
                            };
                        }
                    }
                    _ => {}
                }
                self.preview = data;
                self.dirty_preview = true;
                if self.is_columns_view() {
                    self.dirty_list = true;
                }
            }
        }
    }

    pub(super) fn paint_preview(&mut self) -> Result<()> {
        if !self.scene.preview_open {
            return Ok(());
        }
        if let Some(drive_info) = self.view2.drive.info.clone() {
            let mut hits = std::mem::take(&mut self.view2.drive_hits);
            let hot = self.view2.drive_hot.clone();
            let close_hot = self.preview_close_hot;
            let res = self
                .scene
                .paint_custom_preview(&self.gpu, &self.fonts, &mut |p, w, h| {
                    crate::app::preview_drive_view::paint(
                        p,
                        w,
                        h,
                        &drive_info,
                        close_hot,
                        hot.as_ref(),
                        &mut hits,
                    );
                });
            self.view2.drive_hits = hits;
            return res;
        }
        let entry = self.preview_target().cloned();
        let is_net = self
            .model
            .path
            .eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL);
        let mut ui = std::mem::take(&mut self.preview_ui);
        let vr = {
            let mut info = PaneInfo {
                entry: entry.as_ref(),
                preview: &self.preview,
                is_network: is_net,
                close_hot: self.preview_close_hot,
                ui: &mut ui,
                player: self.media_player.as_ref(),
            };
            self.scene
                .paint_preview(&self.gpu, &self.fonts, &self.icons, &mut info)?
        };
        self.preview_ui = ui;
        if let (Some(ref mut pl), Some(r)) = (&mut self.media_player, vr) {
            let pw = (r.right - r.left).max(2.0).round() as u32;
            let ph = (r.bottom - r.top).max(2.0).round() as u32;
            let _ = pl.ensure_swapchain(&self.gpu, self.scene.preview_video_visual(), pw, ph);
        }
        Ok(())
    }
}
