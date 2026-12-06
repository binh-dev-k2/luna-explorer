//! Thread-local UI Automation snapshot store, command queue, COM guards and geometry helpers.
//! Providers hold only `(hwnd, id)` and read from this UI-thread store without borrowing `App`.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::actionbar::Action;
use crate::layout::Button;
use windows::core::{Error, IUnknown, Interface, Result, HRESULT};
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement};
use windows::Win32::System::Variant::{VT_I4, VT_UNKNOWN};
use windows::Win32::UI::Accessibility::{
    ProviderOptions, ProviderOptions_ServerSideProvider, ProviderOptions_UseComThreading, UiaRect,
    UIA_E_ELEMENTNOTAVAILABLE, UIA_E_ELEMENTNOTENABLED,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the main window when a UIA pattern queues a command for `App`.
pub(crate) const WM_UIA_CMD: u32 = WM_APP + 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BtnId {
    Toolbar(Button),
    Action(Action),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditId {
    Address,
    Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RootChild {
    Btn(BtnId),
    Edit(EditId),
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FocusTarget {
    Address,
    Search,
    ListItem { gen_id: u64, entry: usize },
    List,
    Window,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UiaCmd {
    InvokeButton(BtnId),
    SetAddress(String),
    SetSearch(String),
    FocusEdit(EditId),
    FocusList,
    FocusItem { gen_id: u64, entry: usize },
    SelectItem { gen_id: u64, entry: usize },
    AddSelection { gen_id: u64, entry: usize },
    RemoveSelection { gen_id: u64, entry: usize },
}

#[derive(Clone, Debug)]
pub(crate) struct BtnSnap {
    pub id: BtnId,
    pub name: String,
    pub auto_id: &'static str,
    pub rect: UiaRect,
    pub enabled: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct EditSnap {
    pub id: EditId,
    pub name: String,
    pub auto_id: &'static str,
    pub value: String,
    pub rect: UiaRect,
    pub focused: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ItemSnap {
    pub entry: usize,
    pub name: String,
    pub rect: UiaRect,
    pub selected: bool,
    pub focused: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct UiaSnapshot {
    pub folder_gen: u64,
    pub window_name: String,
    pub window_rect: UiaRect,
    pub buttons: Vec<BtnSnap>,
    pub edits: [EditSnap; 2],
    pub list_name: String,
    pub list_rect: UiaRect,
    pub list_visible: bool,
    pub items: Vec<ItemSnap>,
    pub focus: FocusTarget,
}

impl UiaSnapshot {
    pub(crate) fn root_children(&self) -> Vec<RootChild> {
        let mut out = Vec::with_capacity(self.buttons.len() + 3);
        for b in &self.buttons {
            if matches!(b.id, BtnId::Toolbar(_)) {
                out.push(RootChild::Btn(b.id));
            }
        }
        out.push(RootChild::Edit(EditId::Address));
        out.push(RootChild::Edit(EditId::Search));
        for b in &self.buttons {
            if matches!(b.id, BtnId::Action(_)) {
                out.push(RootChild::Btn(b.id));
            }
        }
        if self.list_visible {
            out.push(RootChild::List);
        }
        out
    }

    pub(crate) fn button(&self, id: BtnId) -> Option<&BtnSnap> {
        self.buttons.iter().find(|b| b.id == id)
    }

    pub(crate) fn edit(&self, id: EditId) -> &EditSnap {
        let [addr, search] = &self.edits;
        match id {
            EditId::Address => addr,
            EditId::Search => search,
        }
    }

    pub(crate) fn item(&self, gen_id: u64, entry: usize) -> Option<&ItemSnap> {
        if !self.list_visible || self.folder_gen != gen_id {
            return None;
        }
        self.items.iter().find(|it| it.entry == entry)
    }

    pub(crate) fn item_pos(&self, gen_id: u64, entry: usize) -> Option<usize> {
        if !self.list_visible || self.folder_gen != gen_id {
            return None;
        }
        self.items.iter().position(|it| it.entry == entry)
    }
}

struct WindowStore {
    snap: UiaSnapshot,
    cmds: VecDeque<UiaCmd>,
    provider_served: bool,
}

thread_local! {
    static STORES: RefCell<HashMap<isize, WindowStore>> = RefCell::new(HashMap::new());
}

pub(crate) fn store_snapshot(hwnd: HWND, snap: UiaSnapshot) {
    let key = hwnd.0 as isize;
    STORES.with(|cell| {
        if let Ok(mut map) = cell.try_borrow_mut() {
            match map.get_mut(&key) {
                Some(st) => st.snap = snap,
                None => {
                    map.insert(
                        key,
                        WindowStore {
                            snap,
                            cmds: VecDeque::new(),
                            provider_served: false,
                        },
                    );
                }
            }
        }
    });
}

pub(crate) fn mark_served(hwnd: HWND) {
    let key = hwnd.0 as isize;
    STORES.with(|cell| {
        if let Ok(mut map) = cell.try_borrow_mut() {
            if let Some(st) = map.get_mut(&key) {
                st.provider_served = true;
            }
        }
    });
}

pub(crate) fn remove_window(hwnd: HWND) -> bool {
    let key = hwnd.0 as isize;
    STORES.with(|cell| {
        cell.try_borrow_mut()
            .ok()
            .and_then(|mut map| map.remove(&key))
            .is_some_and(|st| st.provider_served)
    })
}

pub(crate) fn read<R>(hwnd: isize, f: impl FnOnce(&UiaSnapshot) -> Result<R>) -> Result<R> {
    STORES.with(|cell| {
        let map = cell.try_borrow().map_err(|_| err_fail())?;
        let st = map.get(&hwnd).ok_or_else(err_not_available)?;
        f(&st.snap)
    })
}

pub(crate) fn push_cmd(hwnd: isize, cmd: UiaCmd) -> Result<()> {
    let posted: bool = STORES.with(|cell| -> Result<bool> {
        let mut map = cell.try_borrow_mut().map_err(|_| err_fail())?;
        let st = map.get_mut(&hwnd).ok_or_else(err_not_available)?;
        st.cmds.push_back(cmd);
        Ok(hwnd != 0)
    })?;
    if posted {
        let h = HWND(hwnd as *mut c_void);
        // SAFETY: Posts a private `WM_UIA_CMD` to our own UI-thread window without holding any borrow.
        let _ = unsafe { PostMessageW(Some(h), WM_UIA_CMD, WPARAM(0), LPARAM(0)) };
    }
    Ok(())
}

pub(crate) fn take_cmds(hwnd: HWND) -> Vec<UiaCmd> {
    let key = hwnd.0 as isize;
    STORES.with(|cell| {
        cell.try_borrow_mut()
            .ok()
            .and_then(|mut map| map.get_mut(&key).map(|st| st.cmds.drain(..).collect()))
            .unwrap_or_default()
    })
}

pub(crate) fn server_options() -> ProviderOptions {
    ProviderOptions(ProviderOptions_ServerSideProvider.0 | ProviderOptions_UseComThreading.0)
}

pub(crate) fn err_not_available() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}

pub(crate) fn err_not_enabled() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTENABLED as i32))
}

pub(crate) fn err_fail() -> Error {
    Error::from_hresult(E_FAIL)
}

/// Returns `S_OK` without modifying the caller's pre-zeroed out-pointer (`NULL` COM interface).
pub(crate) fn err_none() -> Error {
    Error::empty()
}

/// Prevents any Rust panic from unwinding across a COM vtable boundary.
///
/// Note: `[profile.release]` uses `panic = "abort"`, so `catch_unwind` only catches panics in
/// debug/test builds; COM callbacks and snapshot code in `uia` must avoid panicking paths
/// (use `.get()`/`?` instead of direct indexing or `.unwrap()`).
pub(crate) fn com_guard<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(err_fail()))
}

pub(crate) fn client_origin(hwnd: HWND) -> (f64, f64) {
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: Converts `(0, 0)` client origin of our window to screen physical pixels.
    if unsafe { ClientToScreen(hwnd, &raw mut pt) }.as_bool() {
        (f64::from(pt.x), f64::from(pt.y))
    } else {
        (0.0, 0.0)
    }
}

pub(crate) fn client_to_screen_rect(
    origin: (f64, f64),
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
) -> UiaRect {
    UiaRect {
        left: origin.0 + f64::from(left),
        top: origin.1 + f64::from(top),
        width: f64::from((right - left).max(0.0)),
        height: f64::from((bottom - top).max(0.0)),
    }
}

pub(crate) fn clip_rect(
    r: (f32, f32, f32, f32),
    bounds: (f32, f32, f32, f32),
) -> Option<(f32, f32, f32, f32)> {
    let l = r.0.max(bounds.0);
    let t = r.1.max(bounds.1);
    let ri = r.2.min(bounds.2);
    let b = r.3.min(bounds.3);
    (ri > l && b > t).then_some((l, t, ri, b))
}

pub(crate) fn rect_contains(r: &UiaRect, x: f64, y: f64) -> bool {
    r.width > 0.0
        && r.height > 0.0
        && x >= r.left
        && x < r.left + r.width
        && y >= r.top
        && y < r.top + r.height
}

pub(crate) fn runtime_id_array(parts: &[i32]) -> Result<*mut SAFEARRAY> {
    // SAFETY: Creates a 1-D `VT_I4` SAFEARRAY owned by the COM caller.
    let sa = unsafe { SafeArrayCreateVector(VT_I4, 0, parts.len() as u32) };
    if sa.is_null() {
        return Err(err_fail());
    }
    for (i, &val) in parts.iter().enumerate() {
        let idx = i as i32;
        // SAFETY: `idx` is within `0..parts.len()` and `&val` points to a valid `i32`.
        if unsafe { SafeArrayPutElement(sa, &raw const idx, (&raw const val).cast()) }.is_err() {
            // SAFETY: Releases the partially filled array on error.
            let _ = unsafe { SafeArrayDestroy(sa) };
            return Err(err_fail());
        }
    }
    Ok(sa)
}

pub(crate) fn unknown_array(items: &[IUnknown]) -> Result<*mut SAFEARRAY> {
    // SAFETY: Creates a 1-D `VT_UNKNOWN` SAFEARRAY owned by the COM caller.
    let sa = unsafe { SafeArrayCreateVector(VT_UNKNOWN, 0, items.len() as u32) };
    if sa.is_null() {
        return Err(err_fail());
    }
    for (i, unk) in items.iter().enumerate() {
        let idx = i as i32;
        // SAFETY: For `VT_UNKNOWN`, `SafeArrayPutElement` takes the raw `IUnknown*` and `AddRef`s it.
        if unsafe { SafeArrayPutElement(sa, &raw const idx, unk.as_raw()) }.is_err() {
            // SAFETY: Releases the partially filled array on error.
            let _ = unsafe { SafeArrayDestroy(sa) };
            return Err(err_fail());
        }
    }
    Ok(sa)
}
