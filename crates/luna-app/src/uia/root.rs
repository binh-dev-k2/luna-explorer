//! Root `Window` UI Automation provider (`IRawElementProviderFragmentRoot`).

use std::ffi::c_void;
use std::ptr::null_mut;

use super::controls::{button_fragment, edit_fragment};
use super::list::{item_fragment, list_fragment};
use super::state::{
    com_guard, err_none, read, rect_contains, server_options, FocusTarget, RootChild,
};
use windows::core::{implement, IUnknown, Result, BSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IRawElementProviderFragment, IRawElementProviderFragmentRoot,
    IRawElementProviderFragmentRoot_Impl, IRawElementProviderFragment_Impl,
    IRawElementProviderSimple, IRawElementProviderSimple_Impl, NavigateDirection,
    NavigateDirection_FirstChild, NavigateDirection_LastChild, NavigateDirection_NextSibling,
    NavigateDirection_Parent, NavigateDirection_PreviousSibling, ProviderOptions,
    UIA_ControlTypePropertyId, UIA_FrameworkIdPropertyId, UIA_IsContentElementPropertyId,
    UIA_IsControlElementPropertyId, UIA_IsEnabledPropertyId, UIA_NamePropertyId,
    UIA_WindowControlTypeId, UiaHostProviderFromHwnd, UiaRect, UIA_PATTERN_ID, UIA_PROPERTY_ID,
};

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot
)]
pub(crate) struct WindowProvider {
    pub hwnd: isize,
}

pub(crate) fn window_simple(hwnd: isize) -> IRawElementProviderSimple {
    WindowProvider { hwnd }.into()
}

pub(crate) fn window_fragment(hwnd: isize) -> IRawElementProviderFragment {
    WindowProvider { hwnd }.into()
}

pub(crate) fn window_root(hwnd: isize) -> IRawElementProviderFragmentRoot {
    WindowProvider { hwnd }.into()
}

pub(crate) fn child_fragment(hwnd: isize, child: RootChild) -> IRawElementProviderFragment {
    match child {
        RootChild::Btn(id) => button_fragment(hwnd, id),
        RootChild::Edit(id) => edit_fragment(hwnd, id),
        RootChild::List => list_fragment(hwnd),
    }
}

pub(crate) fn navigate_root_child(
    hwnd: isize,
    me: RootChild,
    dir: NavigateDirection,
) -> Result<IRawElementProviderFragment> {
    if dir == NavigateDirection_Parent {
        return read(hwnd, |_| Ok(window_fragment(hwnd)));
    }
    if dir != NavigateDirection_NextSibling && dir != NavigateDirection_PreviousSibling {
        return Err(err_none());
    }
    read(hwnd, |snap| {
        let kids = snap.root_children();
        let pos = kids.iter().position(|&c| c == me).ok_or_else(err_none)?;
        let next = if dir == NavigateDirection_NextSibling {
            kids.get(pos + 1).copied()
        } else {
            pos.checked_sub(1).and_then(|i| kids.get(i).copied())
        };
        next.map(|c| child_fragment(hwnd, c)).ok_or_else(err_none)
    })
}

impl IRawElementProviderSimple_Impl for WindowProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(server_options())
    }

    fn GetPatternProvider(&self, _patternid: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(err_none())
    }

    fn GetPropertyValue(&self, propertyid: UIA_PROPERTY_ID) -> Result<VARIANT> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                #[allow(non_upper_case_globals)]
                let v = match propertyid {
                    UIA_ControlTypePropertyId => VARIANT::from(UIA_WindowControlTypeId.0),
                    UIA_NamePropertyId => VARIANT::from(BSTR::from(snap.window_name.as_str())),
                    UIA_IsControlElementPropertyId
                    | UIA_IsContentElementPropertyId
                    | UIA_IsEnabledPropertyId => VARIANT::from(true),
                    UIA_FrameworkIdPropertyId => VARIANT::from(BSTR::from("Luna")),
                    _ => VARIANT::default(),
                };
                Ok(v)
            })
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        com_guard(|| {
            let h = HWND(self.hwnd as *mut c_void);
            // SAFETY: Returns the standard HWND host provider for our own top-level window.
            unsafe { UiaHostProviderFromHwnd(h) }
        })
    }
}

impl IRawElementProviderFragment_Impl for WindowProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                let kids = snap.root_children();
                let pick = match direction {
                    d if d == NavigateDirection_FirstChild => kids.first().copied(),
                    d if d == NavigateDirection_LastChild => kids.last().copied(),
                    _ => None,
                };
                pick.map(|c| child_fragment(self.hwnd, c))
                    .ok_or_else(err_none)
            })
        })
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        // Root HWND fragments return NULL so UI Automation supplies the HWND runtime ID.
        Ok(null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        com_guard(|| read(self.hwnd, |snap| Ok(snap.window_rect)))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(window_root(self.hwnd))
    }
}

impl IRawElementProviderFragmentRoot_Impl for WindowProvider_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                if let Some(b) = snap.buttons.iter().find(|b| rect_contains(&b.rect, x, y)) {
                    return Ok(button_fragment(self.hwnd, b.id));
                }
                if let Some(e) = snap.edits.iter().find(|e| rect_contains(&e.rect, x, y)) {
                    return Ok(edit_fragment(self.hwnd, e.id));
                }
                if snap.list_visible {
                    if let Some(it) = snap.items.iter().find(|it| rect_contains(&it.rect, x, y)) {
                        return Ok(item_fragment(self.hwnd, snap.folder_gen, it.entry));
                    }
                    if rect_contains(&snap.list_rect, x, y) {
                        return Ok(list_fragment(self.hwnd));
                    }
                }
                if rect_contains(&snap.window_rect, x, y) {
                    return Ok(window_fragment(self.hwnd));
                }
                Err(err_none())
            })
        })
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        com_guard(|| {
            read(self.hwnd, |snap| match snap.focus {
                FocusTarget::Address => Ok(edit_fragment(self.hwnd, super::state::EditId::Address)),
                FocusTarget::Search => Ok(edit_fragment(self.hwnd, super::state::EditId::Search)),
                FocusTarget::ListItem { gen_id, entry } => {
                    if snap.item(gen_id, entry).is_some() {
                        Ok(item_fragment(self.hwnd, gen_id, entry))
                    } else if snap.list_visible {
                        Ok(list_fragment(self.hwnd))
                    } else {
                        Err(err_none())
                    }
                }
                FocusTarget::List if snap.list_visible => Ok(list_fragment(self.hwnd)),
                _ => Err(err_none()),
            })
        })
    }
}
