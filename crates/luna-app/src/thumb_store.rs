//! GPU-side cache of thumbnails and per-file icons. Painting asks for an image; a miss is
//! queued as a request for the background worker and the caller draws the type icon until
//! the result arrives and the row repaints.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use luna_core::thumbs::{Image, Outcome, Request, Want};
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap1, ID2D1DeviceContext, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

/// Cached images kept at most (a 96 px thumbnail is ~36 KB of GPU memory).
const MAX_SLOTS: usize = 600;

const THUMB_EXTS: [&str; 26] = [
    "png", "jpg", "jpeg", "jfif", "gif", "bmp", "tif", "tiff", "webp", "heic", "heif", "avif",
    "dng", "cr2", "nef", "mp4", "mkv", "mov", "avi", "wmv", "webm", "m4v", "mpg", "mpeg", "3gp",
    "pdf",
];
const ICON_EXTS: [&str; 7] = ["exe", "lnk", "ico", "url", "cur", "scr", "appref-ms"];

/// Extensions with content thumbnails in the grid.
pub fn has_thumbnail(ext: &str) -> bool {
    THUMB_EXTS.contains(&ext)
}

/// Extensions whose icon is stored in the file itself.
pub fn has_own_icon(ext: &str) -> bool {
    ICON_EXTS.contains(&ext)
}

enum Slot {
    Pending,
    Pixels(Image),
    Bitmap(ID2D1Bitmap1),
    Missing,
}

#[derive(Default)]
pub struct ThumbStore {
    slots: RefCell<HashMap<String, Slot>>,
    /// Keys in insertion order, for eviction.
    order: RefCell<VecDeque<String>>,
    /// Requests collected while painting, sent after the frame.
    wants: RefCell<Vec<Request>>,
}

/// Cache key; the modification time makes edited files fetch a fresh image.
fn key(path: &str, modified: u64, px: u32, want: Want) -> String {
    let t = match want {
        Want::Thumb => 't',
        Want::Icon => 'i',
    };
    format!("{t}{px}|{modified}|{path}")
}

/// Path part of a key.
pub fn key_path(key: &str) -> &str {
    key.splitn(3, '|').nth(2).unwrap_or("")
}

impl ThumbStore {
    /// The image if ready; otherwise `None` (queued on first ask).
    pub fn get(
        &self,
        dc: &ID2D1DeviceContext,
        path: &str,
        modified: u64,
        px: u32,
        want: Want,
    ) -> Option<ID2D1Bitmap1> {
        let k = key(path, modified, px, want);
        let mut slots = self.slots.borrow_mut();
        match slots.get(&k) {
            Some(Slot::Bitmap(b)) => return Some(b.clone()),
            Some(Slot::Pending | Slot::Missing) => return None,
            Some(Slot::Pixels(img)) => {
                let made = bitmap(dc, img);
                let slot = made.clone().map_or(Slot::Missing, Slot::Bitmap);
                slots.insert(k, slot);
                return made;
            }
            None => {}
        }
        self.wants.borrow_mut().push(Request {
            key: k.clone(),
            path: path.to_owned(),
            px,
            want,
        });
        slots.insert(k.clone(), Slot::Pending);
        let mut order = self.order.borrow_mut();
        order.push_back(k);
        while order.len() > MAX_SLOTS {
            if let Some(old) = order.pop_front() {
                slots.remove(&old);
            }
        }
        None
    }

    pub fn take_wants(&self) -> Vec<Request> {
        std::mem::take(&mut *self.wants.borrow_mut())
    }

    /// Stores a worker result. Returns `true` when the slot changed and the row should repaint.
    pub fn arrive(&self, key: String, outcome: Outcome) -> bool {
        let mut slots = self.slots.borrow_mut();
        if !matches!(slots.get(&key), Some(Slot::Pending)) {
            return false;
        }
        match outcome {
            Outcome::Ready(img) => {
                slots.insert(key, Slot::Pixels(img));
                true
            }
            Outcome::Missing => {
                slots.insert(key, Slot::Missing);
                false
            }
            Outcome::Dropped => {
                // Asked again the next time the row paints.
                slots.remove(&key);
                false
            }
        }
    }

    /// Forgets requests still in flight (the worker queue was cleared).
    pub fn forget_pending(&self) {
        self.slots
            .borrow_mut()
            .retain(|_, s| !matches!(s, Slot::Pending));
        self.wants.borrow_mut().clear();
    }

    /// Drops GPU bitmaps (device lost or theme rebuild); pixels are fetched again on demand.
    #[allow(dead_code)]
    pub fn clear(&self) {
        self.slots.borrow_mut().clear();
        self.order.borrow_mut().clear();
    }
}

pub(crate) fn bitmap(dc: &ID2D1DeviceContext, img: &Image) -> Option<ID2D1Bitmap1> {
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
        colorContext: std::mem::ManuallyDrop::new(None),
    };
    let size = D2D_SIZE_U {
        width: img.width,
        height: img.height,
    };
    // SAFETY: `pixels` holds `height` rows of `width * 4` bytes and outlives the call.
    unsafe {
        dc.CreateBitmap(
            size,
            Some(img.pixels.as_ptr().cast()),
            img.width * 4,
            &raw const props,
        )
    }
    .ok()
}

#[cfg(test)]
mod tests {
    use super::{has_own_icon, has_thumbnail, key, key_path, ThumbStore};
    use luna_core::thumbs::{Outcome, Want};

    #[test]
    fn keys_and_kinds() {
        let k = key(r"C:\a|b.png", 7, 96, Want::Thumb);
        assert_eq!(k, r"t96|7|C:\a|b.png");
        assert_eq!(key_path(&k), r"C:\a|b.png");
        assert!(has_thumbnail("jpg") && !has_thumbnail("txt"));
        assert!(has_own_icon("exe") && !has_own_icon("png"));
    }

    #[test]
    fn results_only_land_in_pending_slots() {
        let s = ThumbStore::default();
        let k = key("p", 1, 16, Want::Icon);
        assert!(!s.arrive(k.clone(), Outcome::Missing), "nobody asked");
        s.slots.borrow_mut().insert(k.clone(), super::Slot::Pending);
        assert!(!s.arrive(k.clone(), Outcome::Dropped));
        assert!(s.slots.borrow().get(&k).is_none(), "dropped → ask again");
        s.slots.borrow_mut().insert(k.clone(), super::Slot::Pending);
        s.forget_pending();
        assert!(s.slots.borrow().is_empty());
    }
}
