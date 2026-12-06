//! UI Automation `Button` (`IInvokeProvider`) and `Edit` (`IValueProvider`) providers.

use std::ptr::null_mut;

use super::root::{navigate_root_child, window_root};
use super::state::{
    com_guard, err_none, err_not_available, err_not_enabled, push_cmd, read, runtime_id_array,
    server_options, BtnId, EditId, RootChild, UiaCmd,
};
use crate::layout::Button;
use windows::core::{implement, IUnknown, Result, BOOL, BSTR, PCWSTR};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IInvokeProvider, IInvokeProvider_Impl, IRawElementProviderFragment,
    IRawElementProviderFragmentRoot, IRawElementProviderFragment_Impl, IRawElementProviderSimple,
    IRawElementProviderSimple_Impl, IValueProvider, IValueProvider_Impl, NavigateDirection,
    ProviderOptions, UIA_AutomationIdPropertyId, UIA_ButtonControlTypeId,
    UIA_ControlTypePropertyId, UIA_EditControlTypeId, UIA_HasKeyboardFocusPropertyId,
    UIA_InvokePatternId, UIA_IsContentElementPropertyId, UIA_IsControlElementPropertyId,
    UIA_IsEnabledPropertyId, UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsKeyboardFocusablePropertyId, UIA_IsValuePatternAvailablePropertyId, UIA_NamePropertyId,
    UIA_ValueIsReadOnlyPropertyId, UIA_ValuePatternId, UIA_ValueValuePropertyId,
    UiaAppendRuntimeId, UiaRect, UIA_PATTERN_ID, UIA_PROPERTY_ID,
};

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider
)]
pub(crate) struct ButtonProvider {
    pub hwnd: isize,
    pub id: BtnId,
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IValueProvider)]
pub(crate) struct EditProvider {
    pub hwnd: isize,
    pub id: EditId,
}

pub(crate) fn button_fragment(hwnd: isize, id: BtnId) -> IRawElementProviderFragment {
    ButtonProvider { hwnd, id }.into()
}

pub(crate) fn edit_simple(hwnd: isize, id: EditId) -> IRawElementProviderSimple {
    EditProvider { hwnd, id }.into()
}

pub(crate) fn edit_fragment(hwnd: isize, id: EditId) -> IRawElementProviderFragment {
    EditProvider { hwnd, id }.into()
}

fn toolbar_code(b: Button) -> i32 {
    match b {
        Button::Back => 0,
        Button::Forward => 1,
        Button::Up => 2,
        Button::Refresh => 3,
        Button::Help => 4,
        Button::Settings => 5,
    }
}

impl IRawElementProviderSimple_Impl for ButtonProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(server_options())
    }

    fn GetPatternProvider(&self, patternid: UIA_PATTERN_ID) -> Result<IUnknown> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                snap.button(self.id).ok_or_else(err_not_available)?;
                Ok(())
            })?;
            if patternid == UIA_InvokePatternId {
                let p: IInvokeProvider = ButtonProvider {
                    hwnd: self.hwnd,
                    id: self.id,
                }
                .into();
                Ok(p.into())
            } else {
                Err(err_none())
            }
        })
    }

    fn GetPropertyValue(&self, propertyid: UIA_PROPERTY_ID) -> Result<VARIANT> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                let b = snap.button(self.id).ok_or_else(err_not_available)?;
                #[allow(non_upper_case_globals)]
                let v = match propertyid {
                    UIA_ControlTypePropertyId => VARIANT::from(UIA_ButtonControlTypeId.0),
                    UIA_NamePropertyId => VARIANT::from(BSTR::from(b.name.as_str())),
                    UIA_AutomationIdPropertyId => VARIANT::from(BSTR::from(b.auto_id)),
                    UIA_IsEnabledPropertyId => VARIANT::from(b.enabled),
                    UIA_IsControlElementPropertyId
                    | UIA_IsContentElementPropertyId
                    | UIA_IsInvokePatternAvailablePropertyId => VARIANT::from(true),
                    UIA_IsKeyboardFocusablePropertyId => VARIANT::from(false),
                    _ => VARIANT::default(),
                };
                Ok(v)
            })
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(err_none())
    }
}

impl IRawElementProviderFragment_Impl for ButtonProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                snap.button(self.id).ok_or_else(err_not_available)?;
                Ok(())
            })?;
            navigate_root_child(self.hwnd, RootChild::Btn(self.id), direction)
        })
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        com_guard(|| {
            let (kind, code) = match self.id {
                BtnId::Toolbar(b) => (3, toolbar_code(b)),
                BtnId::Action(a) => (4, a.idx() as i32),
            };
            runtime_id_array(&[UiaAppendRuntimeId as i32, kind, code, 0])
        })
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                snap.button(self.id)
                    .map(|b| b.rect)
                    .ok_or_else(err_not_available)
            })
        })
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

impl IInvokeProvider_Impl for ButtonProvider_Impl {
    fn Invoke(&self) -> Result<()> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                let b = snap.button(self.id).ok_or_else(err_not_available)?;
                if !b.enabled {
                    return Err(err_not_enabled());
                }
                Ok(())
            })?;
            push_cmd(self.hwnd, UiaCmd::InvokeButton(self.id))
        })
    }
}

impl IRawElementProviderSimple_Impl for EditProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(server_options())
    }

    fn GetPatternProvider(&self, patternid: UIA_PATTERN_ID) -> Result<IUnknown> {
        com_guard(|| {
            if patternid == UIA_ValuePatternId {
                let p: IValueProvider = EditProvider {
                    hwnd: self.hwnd,
                    id: self.id,
                }
                .into();
                Ok(p.into())
            } else {
                Err(err_none())
            }
        })
    }

    fn GetPropertyValue(&self, propertyid: UIA_PROPERTY_ID) -> Result<VARIANT> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                let e = snap.edit(self.id);
                #[allow(non_upper_case_globals)]
                let v = match propertyid {
                    UIA_ControlTypePropertyId => VARIANT::from(UIA_EditControlTypeId.0),
                    UIA_NamePropertyId => VARIANT::from(BSTR::from(e.name.as_str())),
                    UIA_AutomationIdPropertyId => VARIANT::from(BSTR::from(e.auto_id)),
                    UIA_ValueValuePropertyId => VARIANT::from(BSTR::from(e.value.as_str())),
                    UIA_ValueIsReadOnlyPropertyId => VARIANT::from(false),
                    UIA_IsControlElementPropertyId
                    | UIA_IsContentElementPropertyId
                    | UIA_IsEnabledPropertyId
                    | UIA_IsKeyboardFocusablePropertyId
                    | UIA_IsValuePatternAvailablePropertyId => VARIANT::from(true),
                    UIA_HasKeyboardFocusPropertyId => VARIANT::from(e.focused),
                    _ => VARIANT::default(),
                };
                Ok(v)
            })
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(err_none())
    }
}

impl IRawElementProviderFragment_Impl for EditProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        com_guard(|| navigate_root_child(self.hwnd, RootChild::Edit(self.id), direction))
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        com_guard(|| {
            let code = match self.id {
                EditId::Address => 0,
                EditId::Search => 1,
            };
            runtime_id_array(&[UiaAppendRuntimeId as i32, 5, code, 0])
        })
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        com_guard(|| read(self.hwnd, |snap| Ok(snap.edit(self.id).rect)))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        com_guard(|| push_cmd(self.hwnd, UiaCmd::FocusEdit(self.id)))
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(window_root(self.hwnd))
    }
}

impl IValueProvider_Impl for EditProvider_Impl {
    fn SetValue(&self, val: &PCWSTR) -> Result<()> {
        com_guard(|| {
            let text = if val.is_null() {
                String::new()
            } else {
                // SAFETY: `val` is a NUL-terminated UTF-16 string passed by UI Automation.
                unsafe { val.to_string() }.map_err(|_| super::state::err_fail())?
            };
            let cmd = match self.id {
                EditId::Address => UiaCmd::SetAddress(text),
                EditId::Search => UiaCmd::SetSearch(text),
            };
            push_cmd(self.hwnd, cmd)
        })
    }

    fn Value(&self) -> Result<BSTR> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                Ok(BSTR::from(snap.edit(self.id).value.as_str()))
            })
        })
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(false.into())
    }
}
