use super::*;

fn ctx(items: usize, folder: bool, background: bool) -> Context {
    Context {
        items,
        zip: false,
        image: false,
        executable: false,
        folder,
        pinned: false,
        favorited: false,
        can_paste: true,
        background,
        searching: false,
        tag_view: false,
        mtp: false,
        shell_extensions: true,
        quick_actions: true,
        multi_side_pages: false,
        can_pin_start: false,
        has_tortoise: false,
    }
}

#[test]
fn entries_fit_the_selection_and_flags() {
    let file = entries(&ctx(1, false, false));
    assert!(file.contains(&Some(Act::Rename)));
    assert!(file.contains(&Some(Act::CopyPath)));
    assert!(!file.contains(&Some(Act::RunAsAdmin)));
    assert!(!file.contains(&Some(Act::OpenNewTab)) && !file.contains(&Some(Act::Paste)));

    let exe_ctx = Context {
        executable: true,
        ..ctx(1, false, false)
    };
    assert!(entries(&exe_ctx).contains(&Some(Act::RunAsAdmin)));

    let no_quick = Context {
        executable: true,
        quick_actions: false,
        ..ctx(1, false, false)
    };
    let no_quick_entries = entries(&no_quick);
    assert!(!no_quick_entries.contains(&Some(Act::RunAsAdmin)));
    assert!(!no_quick_entries.contains(&Some(Act::CopyPath)));
    assert!(!no_quick_entries.contains(&Some(Act::CopyName)));

    let no_shell = Context {
        shell_extensions: false,
        ..ctx(0, false, true)
    };
    assert!(!entries(&no_shell).contains(&Some(Act::More)));

    let folder = entries(&ctx(1, true, false));
    assert!(folder.contains(&Some(Act::Pin)) && folder.contains(&Some(Act::OpenNewTab)));
    let many = entries(&ctx(3, false, false));
    assert!(!many.contains(&Some(Act::Rename)));
    let bg = entries(&ctx(0, false, true));
    assert_eq!(bg[0], Some(Act::Paste));
    assert_eq!(bg.last(), Some(&Some(Act::More)));
}

#[test]
fn layout_hits_and_keyboard_steps() {
    let items = vec![Some(Act::Open), None, Some(Act::Copy)];
    let (w, h) = size(&items, 1.0);
    assert_eq!(w, WIDTH_DIP);
    assert_eq!(h, PAD_DIP * 2.0 + ROW_DIP * 2.0 + SEP_DIP);
    assert_eq!(hit(&items, 1.0, 20.0, PAD_DIP + 5.0), Some(0));
    assert_eq!(hit(&items, 1.0, 20.0, PAD_DIP + ROW_DIP + 2.0), None);
    assert_eq!(step(&items, None, true), Some(0));
    assert_eq!(step(&items, Some(0), true), Some(2));
    assert_eq!(step(&items, Some(0), false), Some(2));
    assert_eq!(
        place(900.0, 700.0, 270.0, 200.0, 1000.0, 800.0),
        (630.0, 500.0)
    );
    assert_eq!(place(10.0, 10.0, 270.0, 200.0, 1000.0, 800.0), (10.0, 10.0));
}

#[test]
fn mtp_context_menu_hides_pc_only_actions() {
    let mtp_file = entries(&Context {
        mtp: true,
        ..ctx(1, false, false)
    });
    assert!(mtp_file.contains(&Some(Act::Open)));
    assert!(mtp_file.contains(&Some(Act::Copy)));
    assert!(mtp_file.contains(&Some(Act::Rename)));
    assert!(mtp_file.contains(&Some(Act::Delete)));
    assert!(!mtp_file.contains(&Some(Act::Cut)));
    assert!(!mtp_file.contains(&Some(Act::Compress)));
    assert!(!mtp_file.contains(&Some(Act::Pin)));
    assert!(!mtp_file.contains(&Some(Act::Favorite)));
    assert!(!mtp_file.contains(&Some(Act::More)));

    let mtp_bg = entries(&Context {
        mtp: true,
        can_paste: true,
        ..ctx(0, false, true)
    });
    assert!(mtp_bg.contains(&Some(Act::Paste)));
    assert!(mtp_bg.contains(&Some(Act::NewFolder)));
    assert!(!mtp_bg.contains(&Some(Act::NewFile)));
}
