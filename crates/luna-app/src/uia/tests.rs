use super::controls::{button_fragment, edit_fragment};
use super::list::item_fragment;
use super::root::window_root;
use super::snapshot::window_title_for;
use super::state::{
    client_to_screen_rect, clip_rect, com_guard, mark_served, read, rect_contains, remove_window,
    store_snapshot, take_cmds, BtnId, BtnSnap, EditId, EditSnap, FocusTarget, ItemSnap, UiaCmd,
    UiaSnapshot,
};
use crate::actionbar::Action;
use crate::layout::Button;
use std::ffi::c_void;
use windows::core::{Interface, HRESULT, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::UI::Accessibility::{
    IInvokeProvider, IRawElementProviderSimple, ISelectionItemProvider, IValueProvider,
    UIA_NamePropertyId, UIA_E_ELEMENTNOTAVAILABLE, UIA_E_ELEMENTNOTENABLED,
};

fn sample_snapshot(folder_gen: u64, origin: (f64, f64)) -> UiaSnapshot {
    UiaSnapshot {
        folder_gen,
        window_name: "Luna Explorer".into(),
        window_rect: client_to_screen_rect(origin, 0.0, 0.0, 1200.0, 800.0),
        buttons: vec![
            BtnSnap {
                id: BtnId::Toolbar(Button::Back),
                name: "Back".into(),
                auto_id: "ToolbarBack",
                rect: client_to_screen_rect(origin, 10.0, 45.0, 44.0, 79.0),
                enabled: false,
            },
            BtnSnap {
                id: BtnId::Action(Action::Copy),
                name: "Copy".into(),
                auto_id: "ActionCopy",
                rect: client_to_screen_rect(origin, 300.0, 89.0, 382.0, 116.0),
                enabled: true,
            },
        ],
        edits: [
            EditSnap {
                id: EditId::Address,
                name: "Address".into(),
                auto_id: "AddressEdit",
                value: r"C:\Work".into(),
                rect: client_to_screen_rect(origin, 160.0, 45.0, 800.0, 79.0),
                focused: false,
            },
            EditSnap {
                id: EditId::Search,
                name: "Search".into(),
                auto_id: "SearchEdit",
                value: String::new(),
                rect: client_to_screen_rect(origin, 810.0, 45.0, 1070.0, 79.0),
                focused: false,
            },
        ],
        list_name: "File list".into(),
        list_rect: client_to_screen_rect(origin, 220.0, 150.0, 1200.0, 770.0),
        list_visible: true,
        items: vec![
            ItemSnap {
                entry: 5,
                name: "notes.txt".into(),
                rect: client_to_screen_rect(origin, 220.0, 150.0, 1200.0, 182.0),
                selected: true,
                focused: true,
            },
            ItemSnap {
                entry: 6,
                name: "report.pdf".into(),
                rect: client_to_screen_rect(origin, 220.0, 182.0, 1200.0, 214.0),
                selected: false,
                focused: false,
            },
        ],
        focus: FocusTarget::ListItem {
            gen_id: folder_gen,
            entry: 5,
        },
    }
}

#[test]
fn client_to_screen_and_clip_handle_dpi_and_bounds() {
    let r = client_to_screen_rect(
        (100.0, 50.0),
        220.0 * 1.5,
        150.0 * 1.5,
        620.0 * 1.5,
        182.0 * 1.5,
    );
    assert_eq!(
        (r.left, r.top, r.width, r.height),
        (430.0, 275.0, 600.0, 48.0)
    );
    assert!(rect_contains(&r, 500.0, 300.0));
    assert!(!rect_contains(&r, 429.0, 300.0));
    assert_eq!(
        clip_rect((0.0, 90.0, 100.0, 130.0), (0.0, 100.0, 100.0, 200.0)),
        Some((0.0, 100.0, 100.0, 130.0))
    );
    assert_eq!(
        clip_rect((0.0, 20.0, 100.0, 99.0), (0.0, 100.0, 100.0, 200.0)),
        None
    );
}

#[test]
fn stale_item_returns_element_not_available_and_live_item_queues_cmds() {
    let hwnd = HWND::default();
    store_snapshot(hwnd, sample_snapshot(7, (10.0, 20.0)));

    // SAFETY: Calling our own in-process COM provider methods on the UI thread.
    unsafe {
        let stale: IRawElementProviderSimple = item_fragment(0, 6, 5).cast().unwrap();
        let err = stale.GetPropertyValue(UIA_NamePropertyId).unwrap_err();
        assert_eq!(err.code(), HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32));

        let offscreen: IRawElementProviderSimple = item_fragment(0, 7, 99).cast().unwrap();
        assert_eq!(
            offscreen
                .GetPropertyValue(UIA_NamePropertyId)
                .unwrap_err()
                .code(),
            HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32)
        );

        let live: ISelectionItemProvider = item_fragment(0, 7, 5).cast().unwrap();
        assert!(live.IsSelected().unwrap().as_bool());
        let second_frag = item_fragment(0, 7, 6);
        second_frag.SetFocus().unwrap();
        let second: ISelectionItemProvider = second_frag.cast().unwrap();
        second.AddToSelection().unwrap();
        live.Select().unwrap();

        let root = window_root(0);
        let hit = root.ElementProviderFromPoint(350.0, 180.0).unwrap();
        assert_eq!(hit.BoundingRectangle().unwrap().left, 230.0);
    }

    assert_eq!(
        take_cmds(hwnd),
        vec![
            UiaCmd::FocusItem {
                gen_id: 7,
                entry: 6
            },
            UiaCmd::AddSelection {
                gen_id: 7,
                entry: 6
            },
            UiaCmd::SelectItem {
                gen_id: 7,
                entry: 5
            },
        ]
    );
    let _ = remove_window(hwnd);
}

#[test]
fn disabled_button_rejects_invoke_and_edit_queues_value() {
    let fake = HWND::default();
    store_snapshot(fake, sample_snapshot(1, (0.0, 0.0)));

    // SAFETY: Calling our own in-process COM providers with dummy HWND (no Win32 PostMessage when 0).
    unsafe {
        let back: IInvokeProvider = button_fragment(0, BtnId::Toolbar(Button::Back))
            .cast()
            .unwrap();
        assert_eq!(
            back.Invoke().unwrap_err().code(),
            HRESULT(UIA_E_ELEMENTNOTENABLED as i32)
        );
        let copy: IInvokeProvider = button_fragment(0, BtnId::Action(Action::Copy))
            .cast()
            .unwrap();
        copy.Invoke().unwrap();

        let search: IValueProvider = edit_fragment(0, EditId::Search).cast().unwrap();
        let wide: Vec<u16> = "cargo".encode_utf16().chain(Some(0)).collect();
        search.SetValue(PCWSTR(wide.as_ptr())).unwrap();
    }

    assert_eq!(
        take_cmds(fake),
        vec![
            UiaCmd::InvokeButton(BtnId::Action(Action::Copy)),
            UiaCmd::SetSearch("cargo".into()),
        ]
    );
    let _ = remove_window(fake);
}

#[test]
fn com_guard_turns_panics_into_e_fail() {
    let err = com_guard::<()>(|| panic!("boom")).unwrap_err();
    assert_eq!(err.code(), E_FAIL);
}

#[test]
fn remove_window_returns_true_only_when_provider_served() {
    let key = 0x5150isize;
    let dummy = HWND(key as *mut c_void);
    assert!(!remove_window(dummy));

    store_snapshot(dummy, sample_snapshot(1, (0.0, 0.0)));
    assert!(!remove_window(dummy));
    assert_eq!(
        read(key, |_| Ok(())).unwrap_err().code(),
        HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32)
    );

    store_snapshot(dummy, sample_snapshot(2, (0.0, 0.0)));
    mark_served(dummy);
    assert!(remove_window(dummy));
    assert!(!remove_window(dummy));
    assert_eq!(
        read(key, |_| Ok(())).unwrap_err().code(),
        HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32)
    );
}

#[test]
fn window_title_includes_folder_and_en_dash() {
    assert_eq!(window_title_for("src"), "src \u{2013} Luna Explorer");
    assert_eq!(
        window_title_for("Trang chủ"),
        "Trang chủ \u{2013} Luna Explorer"
    );
    assert_eq!(window_title_for(""), "Luna Explorer");
}
