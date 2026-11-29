//! Real Windows shell icons, rendered as Direct2D bitmaps and cached per file type.
//!
//! Icons are looked up by *type* (folder, extension) with `SHGFI_USEFILEATTRIBUTES`, so the
//! lookup never touches the disk and is cheap enough for the UI thread. Per-file icons
//! (`.exe`, `.lnk`, `.ico`) and thumbnails come from the background worker via [`ThumbStore`].
//!
//! [`ThumbStore`]: crate::thumb_store::ThumbStore

use std::cell::RefCell;
use std::collections::HashMap;

use luna_core::FileEntry;
use windows::core::{Result, PCWSTR};
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap1, ID2D1DeviceContext};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES,
    SHIL_EXTRALARGE, SHIL_LARGE,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

/// Extensions whose icon differs per file; the type icon is the placeholder until the
/// worker delivers the real one.
const PER_FILE_EXTS: [&str; 5] = ["exe", "lnk", "ico", "url", "cur"];

/// Cache key for an entry's icon.
pub fn icon_key(entry: &FileEntry) -> String {
    if entry.is_dir {
        return "<dir>".to_owned();
    }
    let ext = entry.ext();
    if ext.is_empty() {
        "<file>".to_owned()
    } else {
        ext
    }
}

/// Pseudo file name handed to the shell for a key (only the extension matters).
fn probe_name(key: &str) -> String {
    match key {
        "<dir>" => "folder".to_owned(),
        "<file>" => "file".to_owned(),
        ext if PER_FILE_EXTS.contains(&ext) => format!("generic.{ext}"),
        ext => format!("x.{ext}"),
    }
}

pub struct IconCache {
    wic: IWICImagingFactory,
    list: IImageList,
    /// 48 px (at 96 DPI) list for the grid view.
    list_xl: IImageList,
    bitmaps: RefCell<HashMap<String, Option<ID2D1Bitmap1>>>,
    /// Thumbnails and per-file icons from the background worker.
    pub thumbs: crate::thumb_store::ThumbStore,
}

impl IconCache {
    /// Requires COM to be initialized on this thread.
    pub fn new() -> Result<Self> {
        // SAFETY: Standard in-proc WIC factory creation on a COM-initialized thread.
        let wic: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }?;
        // SAFETY: Returns the shell's shared 32x32 (at 96 DPI) system image list.
        let list: IImageList = unsafe { SHGetImageList(SHIL_LARGE as i32) }?;
        // SAFETY: Same shared system image list at the extra-large size.
        let list_xl: IImageList = unsafe { SHGetImageList(SHIL_EXTRALARGE as i32) }?;
        Ok(Self {
            wic,
            list,
            list_xl,
            bitmaps: RefCell::new(HashMap::new()),
            thumbs: crate::thumb_store::ThumbStore::default(),
        })
    }

    /// Bitmap for `entry`, created on first use with `dc`'s device. `None` if the shell has none.
    pub fn get(&self, dc: &ID2D1DeviceContext, entry: &FileEntry) -> Option<ID2D1Bitmap1> {
        let key = icon_key(entry);
        if let Some(hit) = self.bitmaps.borrow().get(&key) {
            return hit.clone();
        }
        let bitmap = self.create(dc, &key, entry.is_dir).ok();
        self.bitmaps.borrow_mut().insert(key, bitmap.clone());
        bitmap
    }

    fn create(&self, dc: &ID2D1DeviceContext, key: &str, is_dir: bool) -> Result<ID2D1Bitmap1> {
        let attrs = if is_dir {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_NORMAL
        };
        let hicon = self.shell_icon_for(&probe_name(key), attrs, true)?;
        let result = self.to_bitmap(dc, hicon);
        // SAFETY: Destroying the icon we received from the image list, exactly once.
        let _ = unsafe { DestroyIcon(hicon) };
        result
    }

    /// Extra-large type icon for the grid view.
    pub fn get_large(&self, dc: &ID2D1DeviceContext, entry: &FileEntry) -> Option<ID2D1Bitmap1> {
        let key = format!("xl:{}", icon_key(entry));
        if let Some(hit) = self.bitmaps.borrow().get(&key) {
            return hit.clone();
        }
        let attrs = if entry.is_dir {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_NORMAL
        };
        let bitmap = self
            .icon_index(&probe_name(&icon_key(entry)), attrs, true)
            .ok()
            .and_then(|idx| {
                // SAFETY: Index from the shared system image list; we destroy the HICON below.
                let hicon = unsafe { self.list_xl.GetIcon(idx, ILD_TRANSPARENT.0) }.ok()?;
                let b = self.to_bitmap(dc, hicon).ok();
                // SAFETY: Destroying the icon we received, exactly once.
                let _ = unsafe { DestroyIcon(hicon) };
                b
            });
        self.bitmaps.borrow_mut().insert(key, bitmap.clone());
        bitmap
    }

    /// Bitmap for a real path (special folders and drives have their own icons). Touches the
    /// path, so use it only for local well-known locations.
    pub fn get_for_path(&self, dc: &ID2D1DeviceContext, path: &str) -> Option<ID2D1Bitmap1> {
        let key = format!("path:{}", path.to_lowercase());
        if let Some(hit) = self.bitmaps.borrow().get(&key) {
            return hit.clone();
        }
        let bitmap = self
            .shell_icon_for(path, FILE_ATTRIBUTE_NORMAL, false)
            .ok()
            .and_then(|hicon| {
                let b = self.to_bitmap(dc, hicon).ok();
                // SAFETY: Destroying the icon we received, exactly once.
                let _ = unsafe { DestroyIcon(hicon) };
                b
            });
        self.bitmaps.borrow_mut().insert(key, bitmap.clone());
        bitmap
    }

    #[cfg(test)]
    fn shell_icon(&self, key: &str, is_dir: bool) -> Result<HICON> {
        let attrs = if is_dir {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_NORMAL
        };
        self.shell_icon_for(&probe_name(key), attrs, true)
    }

    /// System image list index for a name (by type) or a real path.
    fn icon_index(
        &self,
        name: &str,
        attrs: windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
        by_type: bool,
    ) -> Result<i32> {
        let wide = luna_core::path::to_wide_z(name);
        let mut info = SHFILEINFOW::default();
        let flags = if by_type {
            SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES
        } else {
            SHGFI_SYSICONINDEX
        };
        // SAFETY: `wide` is NUL-terminated and `info` is a correctly sized out struct.
        let ok = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                attrs,
                Some(&raw mut info),
                size_of::<SHFILEINFOW>() as u32,
                flags,
            )
        };
        if ok == 0 {
            return Err(windows::core::Error::from(
                windows::Win32::Foundation::E_FAIL,
            ));
        }
        Ok(info.iIcon)
    }

    /// Large (32 px at 96 DPI) shell icon. Caller must `DestroyIcon` it.
    fn shell_icon_for(
        &self,
        name: &str,
        attrs: windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
        by_type: bool,
    ) -> Result<HICON> {
        let idx = self.icon_index(name, attrs, by_type)?;
        // SAFETY: Index came from the same system image list.
        unsafe { self.list.GetIcon(idx, ILD_TRANSPARENT.0) }
    }

    fn to_bitmap(&self, dc: &ID2D1DeviceContext, hicon: HICON) -> Result<ID2D1Bitmap1> {
        // SAFETY: WIC objects are used on the creating thread; the HICON is valid for the call.
        unsafe {
            let source = self.wic.CreateBitmapFromHICON(hicon)?;
            let converter = self.wic.CreateFormatConverter()?;
            converter.Initialize(
                &source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeMedianCut,
            )?;
            dc.CreateBitmapFromWicBitmap(&converter, None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{icon_key, probe_name};
    use luna_core::FileEntry;

    fn e(name: &str, is_dir: bool) -> FileEntry {
        FileEntry {
            name: name.into(),
            is_dir,
            size: 0,
            modified: 0,
            created: 0,
            attrs: 0,
        }
    }

    #[test]
    fn shell_returns_icons_for_folders_and_types() {
        use super::IconCache;
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
        // SAFETY: Test thread initializes its own STA.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let cache = IconCache::new().expect("WIC + system image list");
        for (key, is_dir) in [
            ("<dir>", true),
            ("txt", false),
            ("<file>", false),
            ("exe", false),
        ] {
            let icon = cache.shell_icon(key, is_dir).expect("shell icon");
            assert!(!icon.is_invalid());
            // SAFETY: WIC conversion of a valid icon, then destroy it once.
            unsafe {
                let wic = cache.wic.CreateBitmapFromHICON(icon).expect("wic bitmap");
                let (mut w, mut h) = (0, 0);
                wic.GetSize(&raw mut w, &raw mut h).expect("size");
                assert!(w >= 16 && h >= 16);
                let _ = DestroyIcon(icon);
            }
        }
    }

    #[test]
    fn keys_group_by_type() {
        assert_eq!(icon_key(&e("Photos", true)), "<dir>");
        assert_eq!(icon_key(&e("a.PNG", false)), "png");
        assert_eq!(icon_key(&e("Makefile", false)), "<file>");
        assert_eq!(probe_name("png"), "x.png");
        assert_eq!(probe_name("exe"), "generic.exe");
        assert_eq!(probe_name("<dir>"), "folder");
    }
}
