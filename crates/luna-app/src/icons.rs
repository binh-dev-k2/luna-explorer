//! Real Windows shell icons, extracted off the UI thread and cached as Direct2D bitmaps.
//!
//! `spawn_early()` starts the COM STA worker alongside GPU initialization and pre-warms common
//! file/folder icons. Frame 1 waits briefly (`<= 40 ms`) for visible icons before painting,
//! falling back to Segoe Fluent glyphs for anything still pending.

#[path = "icon_worker.rs"]
mod worker;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use luna_core::thumbs::Image;
use luna_core::FileEntry;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap1, ID2D1DeviceContext};

pub use worker::PendingIcons;
use worker::{IconReply, IconReq};

/// Posted by the background icon worker when decoded shell icons are queued.
pub(crate) const WM_ICONS_READY: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 22;

/// Extensions whose icon differs per file; the type icon is cached until the worker delivers
/// the real per-file icon.
const PER_FILE_EXTS: [&str; 5] = ["exe", "lnk", "ico", "url", "cur"];

/// Starts the background COM STA shell-icon worker (and pre-warming) before the window exists.
pub fn spawn_early() -> PendingIcons {
    worker::spawn(WM_ICONS_READY, probe_name, home_warm_paths)
}

/// Shell path icons the Home page shows first (known folders and drive roots), as
/// `(cache key, path)` pairs matching `IconCache::prefetch_path`.
fn home_warm_paths() -> Vec<(String, String)> {
    let places = luna_core::places::known_folders()
        .into_iter()
        .map(|p| p.path);
    places
        .chain(luna_core::places::drive_roots())
        .map(|path| (path_key(&path), path))
        .collect()
}

fn path_key(path: &str) -> String {
    format!("path:{}", path.to_lowercase())
}

/// Cache key for an entry's icon without heap allocation for folders/plain files.
fn icon_key_cow(entry: &FileEntry) -> std::borrow::Cow<'static, str> {
    if entry.is_dir {
        return std::borrow::Cow::Borrowed("<dir>");
    }
    let ext = entry.ext();
    if ext.is_empty() {
        std::borrow::Cow::Borrowed("<file>")
    } else {
        std::borrow::Cow::Owned(ext)
    }
}

/// Cache key for an entry's icon.
pub fn icon_key(entry: &FileEntry) -> String {
    icon_key_cow(entry).into_owned()
}

/// Pseudo file name handed to the shell for a key (only the extension matters).
pub(super) fn probe_name(key: &str) -> String {
    match key {
        "<dir>" => "folder".to_owned(),
        "<file>" => "file".to_owned(),
        ext if PER_FILE_EXTS.contains(&ext) => format!("generic.{ext}"),
        ext => format!("x.{ext}"),
    }
}

enum Slot {
    Pending,
    Pixels(Image),
    Bitmap(ID2D1Bitmap1),
    Missing,
}

pub struct IconCache {
    slots: RefCell<HashMap<String, Slot>>,
    wants: RefCell<Vec<IconReq>>,
    worker_tx: Sender<Vec<IconReq>>,
    reply_rx: Receiver<IconReply>,
    wake: Arc<AtomicBool>,
    hwnd: Arc<AtomicUsize>,
    /// Thumbnails and per-file icons from the background worker.
    pub thumbs: crate::thumb_store::ThumbStore,
}

impl IconCache {
    /// Connects `IconCache` to the worker launched at startup (`spawn_early`).
    pub fn from_pending(pending: PendingIcons) -> Self {
        let cache = Self {
            slots: RefCell::new(HashMap::new()),
            wants: RefCell::new(Vec::new()),
            worker_tx: pending.req_tx,
            reply_rx: pending.reply_rx,
            wake: pending.wake,
            hwnd: pending.hwnd,
            thumbs: crate::thumb_store::ThumbStore::default(),
        };
        cache.drain_ready();
        cache
    }

    /// Arms `hwnd` so any icon finished later posts `WM_ICONS_READY`. Returns `true` when at least
    /// one requested key is still `Pending` (so a post-commit wakeup may be needed).
    pub fn attach_hwnd(&self, hwnd: usize) -> bool {
        let had_pending = self.has_pending();
        self.hwnd.store(hwnd, Ordering::SeqCst);
        had_pending
    }

    /// Discards GPU-bound D2D bitmaps (e.g. adapter/device recreation) while keeping pending/raw state.
    pub fn drop_gpu_bitmaps(&self) {
        self.slots
            .borrow_mut()
            .retain(|_, s| !matches!(s, Slot::Bitmap(_)));
        self.thumbs.drop_gpu_bitmaps();
    }

    /// `true` if any previously requested key has not finished decoding yet.
    pub fn has_pending(&self) -> bool {
        self.slots
            .borrow()
            .values()
            .any(|s| matches!(s, Slot::Pending))
    }

    /// Enqueues a small type icon if missing; returns its cache key.
    pub fn prefetch_small(&self, entry: &FileEntry) -> String {
        let key = icon_key(entry);
        let req_key = key.clone();
        self.enqueue_if_absent(key.clone(), || IconReq::SmallType {
            cache_key: req_key.clone(),
            probe: probe_name(&req_key),
            is_dir: entry.is_dir,
        });
        key
    }

    /// Enqueues a large (`48 px`) type icon if missing; returns its cache key.
    pub fn prefetch_large(&self, entry: &FileEntry) -> String {
        let type_key = icon_key(entry);
        let key = format!("xl:{type_key}");
        let req_key = key.clone();
        self.enqueue_if_absent(key.clone(), || IconReq::LargeType {
            cache_key: req_key,
            probe: probe_name(&type_key),
            is_dir: entry.is_dir,
        });
        key
    }

    /// Enqueues a shell path icon if missing; returns its cache key.
    pub fn prefetch_path(&self, path: &str) -> String {
        let key = path_key(path);
        let req_key = key.clone();
        self.enqueue_if_absent(key.clone(), || IconReq::RealPath {
            cache_key: req_key,
            path: path.to_owned(),
        });
        key
    }

    /// Waits with `recv_timeout` up to `budget` total until every key in `keys` is resolved.
    pub fn wait_for(&self, keys: &[String], budget: Duration) {
        self.flush_requests();
        self.drain_ready();
        if self.all_resolved(keys) {
            return;
        }
        let deadline = Instant::now() + budget;
        loop {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            match self.reply_rx.recv_timeout(deadline - now) {
                Ok(reply) => {
                    self.store_reply(reply);
                    while let Ok(more) = self.reply_rx.try_recv() {
                        self.store_reply(more);
                    }
                    if self.all_resolved(keys) {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    }

    /// `true` when no key in `keys` is still waiting on the background worker.
    pub fn all_resolved(&self, keys: &[String]) -> bool {
        let slots = self.slots.borrow();
        keys.iter()
            .all(|k| !matches!(slots.get(k), Some(Slot::Pending)))
    }

    /// Sends any queued icon requests collected during painting to the background worker.
    pub fn flush_requests(&self) {
        let batch = std::mem::take(&mut *self.wants.borrow_mut());
        if !batch.is_empty() {
            let _ = self.worker_tx.send(batch);
        }
    }

    /// Drains decoded icon pixel buffers from the worker; returns `true` when any previously
    /// requested (`Pending`) slot became ready with pixels.
    pub fn drain_ready(&self) -> bool {
        self.wake.store(false, Ordering::Release);
        let mut pending_ready = false;
        while let Ok(reply) = self.reply_rx.try_recv() {
            if self.store_reply(reply) {
                pending_ready = true;
            }
        }
        pending_ready
    }

    fn store_reply(&self, reply: IconReply) -> bool {
        let mut slots = self.slots.borrow_mut();
        let was_pending = matches!(slots.get(&reply.cache_key), Some(Slot::Pending));
        match reply.image {
            Some(img) => {
                slots.insert(reply.cache_key, Slot::Pixels(img));
                was_pending
            }
            None => {
                if was_pending {
                    slots.insert(reply.cache_key, Slot::Missing);
                }
                false
            }
        }
    }

    /// Small (32 px at 96 DPI) shell icon by type; `None` while pending (queued on first ask).
    pub fn get(&self, dc: &ID2D1DeviceContext, entry: &FileEntry) -> Option<ID2D1Bitmap1> {
        let key = icon_key_cow(entry);
        self.lookup_or_queue(dc, &key, || IconReq::SmallType {
            cache_key: key.to_string(),
            probe: probe_name(&key),
            is_dir: entry.is_dir,
        })
    }

    /// Extra-large (48 px at 96 DPI) type icon for the grid view.
    pub fn get_large(&self, dc: &ID2D1DeviceContext, entry: &FileEntry) -> Option<ID2D1Bitmap1> {
        let type_key = icon_key_cow(entry);
        let cache_key: std::borrow::Cow<'static, str> = match type_key.as_ref() {
            "<dir>" => std::borrow::Cow::Borrowed("xl:<dir>"),
            "<file>" => std::borrow::Cow::Borrowed("xl:<file>"),
            ext => std::borrow::Cow::Owned(format!("xl:{ext}")),
        };
        self.lookup_or_queue(dc, &cache_key, || IconReq::LargeType {
            cache_key: cache_key.to_string(),
            probe: probe_name(&type_key),
            is_dir: entry.is_dir,
        })
    }

    /// Shell icon for a real local path (special folders and drives).
    pub fn get_for_path(&self, dc: &ID2D1DeviceContext, path: &str) -> Option<ID2D1Bitmap1> {
        let cache_key = path_key(path);
        let req_key = cache_key.clone();
        self.lookup_or_queue(dc, &cache_key, || IconReq::RealPath {
            cache_key: req_key,
            path: path.to_owned(),
        })
    }

    fn enqueue_if_absent<F>(&self, cache_key: String, make_req: F)
    where
        F: FnOnce() -> IconReq,
    {
        let mut slots = self.slots.borrow_mut();
        if slots.contains_key(&cache_key) {
            return;
        }
        slots.insert(cache_key, Slot::Pending);
        drop(slots);
        self.wants.borrow_mut().push(make_req());
    }

    fn lookup_or_queue<F>(
        &self,
        dc: &ID2D1DeviceContext,
        cache_key: &str,
        make_req: F,
    ) -> Option<ID2D1Bitmap1>
    where
        F: FnOnce() -> IconReq,
    {
        let mut slots = self.slots.borrow_mut();
        match slots.get(cache_key) {
            Some(Slot::Bitmap(b)) => return Some(b.clone()),
            Some(Slot::Pending | Slot::Missing) => return None,
            Some(Slot::Pixels(img)) => {
                let made = crate::thumb_store::bitmap(dc, img);
                let slot = made.clone().map_or(Slot::Missing, Slot::Bitmap);
                slots.insert(cache_key.to_owned(), slot);
                return made;
            }
            None => {}
        }
        slots.insert(cache_key.to_owned(), Slot::Pending);
        drop(slots);
        self.wants.borrow_mut().push(make_req());
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{icon_key, probe_name, worker::ShellIcons};
    use luna_core::FileEntry;

    fn file(name: &str, is_dir: bool) -> FileEntry {
        FileEntry {
            name: name.to_owned(),
            is_dir,
            size: 0,
            modified: 0,
            created: 0,
            attrs: 0,
        }
    }

    #[test]
    fn icon_keys_handle_dirs_exts_and_no_ext() {
        assert_eq!(icon_key(&file("src", true)), "<dir>");
        assert_eq!(icon_key(&file("README", false)), "<file>");
        assert_eq!(icon_key(&file("Note.TXT", false)), "txt");
    }

    #[test]
    fn shell_returns_icons_for_folders_and_types() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
        // SAFETY: Test thread initializes its own STA.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let shell = ShellIcons::new().expect("WIC + system image list");
        for (key, is_dir) in [
            ("<dir>", true),
            ("txt", false),
            ("<file>", false),
            ("exe", false),
        ] {
            let icon = shell
                .shell_icon(&probe_name(key), is_dir)
                .expect("shell icon");
            assert!(!icon.is_invalid());
            assert!(shell.has_wic_bitmap(icon));
            // SAFETY: Destroy the HICON retrieved above, once.
            unsafe {
                let _ = DestroyIcon(icon);
            }
        }
    }
}
