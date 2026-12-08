use super::{icon_key, probe_name, worker::ShellIcons, IconCache, Image, Slot};
use luna_core::FileEntry;

fn file(name: &str, is_dir: bool) -> FileEntry {
    FileEntry::new(name.to_owned(), is_dir, 0, 0, 0, 0)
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

#[test]
fn gpu_bitmap_drop_keeps_pixels_and_missing_dir_retries() {
    let cache = IconCache::from_pending(super::worker::PendingIcons {
        req_tx: std::sync::mpsc::channel().0,
        reply_rx: std::sync::mpsc::channel().1,
        wake: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        hwnd: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    });
    cache
        .slots
        .borrow_mut()
        .insert("<dir>".into(), Slot::Pending);
    assert!(!cache.store_reply(super::worker::IconReply {
        cache_key: "<dir>".into(),
        image: None,
    }));
    assert!(!cache.slots.borrow().contains_key("<dir>"));

    cache.slots.borrow_mut().insert(
        "<dir>".into(),
        Slot::Ready {
            pixels: Image {
                width: 1,
                height: 1,
                pixels: vec![0, 0, 0, 255],
            },
            bitmap: None,
        },
    );
    cache.drop_gpu_bitmaps();
    assert!(matches!(
        cache.slots.borrow().get("<dir>"),
        Some(Slot::Ready { bitmap: None, .. })
    ));
}
