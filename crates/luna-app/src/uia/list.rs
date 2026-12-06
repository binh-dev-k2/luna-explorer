//! UI Automation `List` (`ISelectionProvider`) and visible `ListItem` (`ISelectionItemProvider`).

use std::ptr::null_mut;

use super::root::{navigate_root_child, window_root};
use super::state::{
    com_guard, err_none, err_not_available, push_cmd, read, runtime_id_array, server_options,
    unknown_array, FocusTarget, RootChild, UiaCmd,
};
use windows::core::{implement, IUnknown, Interface, Result, BOOL, BSTR};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IRawElementProviderFragment, IRawElementProviderFragmentRoot, IRawElementProviderFragment_Impl,
    IRawElementProviderSimple, IRawElementProviderSimple_Impl, ISelectionItemProvider,
    ISelectionItemProvider_Impl, ISelectionProvider, ISelectionProvider_Impl, NavigateDirection,
    NavigateDirection_FirstChild, NavigateDirection_LastChild, NavigateDirection_NextSibling,
    NavigateDirection_Parent, NavigateDirection_PreviousSibling, ProviderOptions,
    UIA_AutomationIdPropertyId, UIA_ControlTypePropertyId, UIA_HasKeyboardFocusPropertyId,
    UIA_IsContentElementPropertyId, UIA_IsControlElementPropertyId, UIA_IsEnabledPropertyId,
    UIA_IsKeyboardFocusablePropertyId, UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsSelectionPatternAvailablePropertyId, UIA_ListControlTypeId, UIA_ListItemControlTypeId,
    UIA_NamePropertyId, UIA_SelectionCanSelectMultiplePropertyId,
    UIA_SelectionIsSelectionRequiredPropertyId, UIA_SelectionItemIsSelectedPropertyId,
    UIA_SelectionItemPatternId, UIA_SelectionPatternId, UiaAppendRuntimeId, UiaRect,
    UIA_PATTERN_ID, UIA_PROPERTY_ID,
};

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    ISelectionProvider
)]
pub(crate) struct FileListProvider {
    pub hwnd: isize,
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    ISelectionItemProvider
)]
pub(crate) struct FileItemProvider {
    pub hwnd: isize,
    pub gen_id: u64,
    pub entry: usize,
}

pub(crate) fn list_simple(hwnd: isize) -> IRawElementProviderSimple {
    FileListProvider { hwnd }.into()
}

pub(crate) fn list_fragment(hwnd: isize) -> IRawElementProviderFragment {
    FileListProvider { hwnd }.into()
}

pub(crate) fn item_simple(hwnd: isize, gen_id: u64, entry: usize) -> IRawElementProviderSimple {
    FileItemProvider {
        hwnd,
        gen_id,
        entry,
    }
    .into()
}

pub(crate) fn item_fragment(hwnd: isize, gen_id: u64, entry: usize) -> IRawElementProviderFragment {
    FileItemProvider {
        hwnd,
        gen_id,
        entry,
    }
    .into()
}

impl IRawElementProviderSimple_Impl for FileListProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(server_options())
    }

    fn GetPatternProvider(&self, patternid: UIA_PATTERN_ID) -> Result<IUnknown> {
        com_guard(|| {
            if patternid == UIA_SelectionPatternId {
                let p: ISelectionProvider = FileListProvider { hwnd: self.hwnd }.into();
                Ok(p.into())
            } else {
                Err(err_none())
            }
        })
    }

    fn GetPropertyValue(&self, propertyid: UIA_PROPERTY_ID) -> Result<VARIANT> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                if !snap.list_visible {
                    return Err(err_not_available());
                }
                #[allow(non_upper_case_globals)]
                let v = match propertyid {
                    UIA_ControlTypePropertyId => VARIANT::from(UIA_ListControlTypeId.0),
                    UIA_NamePropertyId => VARIANT::from(BSTR::from(snap.list_name.as_str())),
                    UIA_AutomationIdPropertyId => VARIANT::from(BSTR::from("FileList")),
                    UIA_IsControlElementPropertyId
                    | UIA_IsContentElementPropertyId
                    | UIA_IsEnabledPropertyId
                    | UIA_IsKeyboardFocusablePropertyId
                    | UIA_IsSelectionPatternAvailablePropertyId
                    | UIA_SelectionCanSelectMultiplePropertyId => VARIANT::from(true),
                    UIA_SelectionIsSelectionRequiredPropertyId => VARIANT::from(false),
                    UIA_HasKeyboardFocusPropertyId => {
                        VARIANT::from(snap.focus == FocusTarget::List)
                    }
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

impl IRawElementProviderFragment_Impl for FileListProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        com_guard(|| match direction {
            d if d == NavigateDirection_FirstChild => read(self.hwnd, |snap| {
                if !snap.list_visible {
                    return Err(err_not_available());
                }
                snap.items
                    .first()
                    .map(|it| item_fragment(self.hwnd, snap.folder_gen, it.entry))
                    .ok_or_else(err_none)
            }),
            d if d == NavigateDirection_LastChild => read(self.hwnd, |snap| {
                if !snap.list_visible {
                    return Err(err_not_available());
                }
                snap.items
                    .last()
                    .map(|it| item_fragment(self.hwnd, snap.folder_gen, it.entry))
                    .ok_or_else(err_none)
            }),
            dir => navigate_root_child(self.hwnd, RootChild::List, dir),
        })
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        com_guard(|| runtime_id_array(&[UiaAppendRuntimeId as i32, 1, 0, 0]))
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                if !snap.list_visible {
                    return Err(err_not_available());
                }
                Ok(snap.list_rect)
            })
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        com_guard(|| push_cmd(self.hwnd, UiaCmd::FocusList))
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(window_root(self.hwnd))
    }
}

impl ISelectionProvider_Impl for FileListProvider_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        com_guard(|| {
            let selected: Vec<IUnknown> = read(self.hwnd, |snap| {
                if !snap.list_visible {
                    return Err(err_not_available());
                }
                let mut out = Vec::new();
                for it in snap.items.iter().filter(|it| it.selected) {
                    let p: IRawElementProviderSimple =
                        item_simple(self.hwnd, snap.folder_gen, it.entry);
                    out.push(p.cast()?);
                }
                Ok(out)
            })?;
            unknown_array(&selected)
        })
    }

    fn CanSelectMultiple(&self) -> Result<BOOL> {
        Ok(true.into())
    }

    fn IsSelectionRequired(&self) -> Result<BOOL> {
        Ok(false.into())
    }
}

impl IRawElementProviderSimple_Impl for FileItemProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(server_options())
    }

    fn GetPatternProvider(&self, patternid: UIA_PATTERN_ID) -> Result<IUnknown> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                snap.item(self.gen_id, self.entry)
                    .ok_or_else(err_not_available)?;
                Ok(())
            })?;
            if patternid == UIA_SelectionItemPatternId {
                let p: ISelectionItemProvider = FileItemProvider {
                    hwnd: self.hwnd,
                    gen_id: self.gen_id,
                    entry: self.entry,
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
                let it = snap
                    .item(self.gen_id, self.entry)
                    .ok_or_else(err_not_available)?;
                #[allow(non_upper_case_globals)]
                let v = match propertyid {
                    UIA_ControlTypePropertyId => VARIANT::from(UIA_ListItemControlTypeId.0),
                    UIA_NamePropertyId => VARIANT::from(BSTR::from(it.name.as_str())),
                    UIA_IsControlElementPropertyId
                    | UIA_IsContentElementPropertyId
                    | UIA_IsEnabledPropertyId
                    | UIA_IsKeyboardFocusablePropertyId
                    | UIA_IsSelectionItemPatternAvailablePropertyId => VARIANT::from(true),
                    UIA_HasKeyboardFocusPropertyId => VARIANT::from(it.focused),
                    UIA_SelectionItemIsSelectedPropertyId => VARIANT::from(it.selected),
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

impl IRawElementProviderFragment_Impl for FileItemProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                let pos = snap
                    .item_pos(self.gen_id, self.entry)
                    .ok_or_else(err_not_available)?;
                match direction {
                    d if d == NavigateDirection_Parent => Ok(list_fragment(self.hwnd)),
                    d if d == NavigateDirection_NextSibling => snap
                        .items
                        .get(pos + 1)
                        .map(|it| item_fragment(self.hwnd, self.gen_id, it.entry))
                        .ok_or_else(err_none),
                    d if d == NavigateDirection_PreviousSibling => pos
                        .checked_sub(1)
                        .and_then(|i| snap.items.get(i))
                        .map(|it| item_fragment(self.hwnd, self.gen_id, it.entry))
                        .ok_or_else(err_none),
                    _ => Err(err_none()),
                }
            })
        })
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        com_guard(|| {
            runtime_id_array(&[
                UiaAppendRuntimeId as i32,
                2,
                (self.gen_id & 0x7FFF_FFFF) as i32,
                self.entry as i32,
            ])
        })
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                snap.item(self.gen_id, self.entry)
                    .map(|it| it.rect)
                    .ok_or_else(err_not_available)
            })
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        queue_item_cmd(
            self.hwnd,
            self.gen_id,
            self.entry,
            UiaCmd::FocusItem {
                gen_id: self.gen_id,
                entry: self.entry,
            },
        )
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(window_root(self.hwnd))
    }
}

fn queue_item_cmd(hwnd: isize, gen_id: u64, entry: usize, cmd: UiaCmd) -> Result<()> {
    com_guard(|| {
        read(hwnd, |snap| {
            snap.item(gen_id, entry)
                .ok_or_else(err_not_available)
                .map(|_| ())
        })?;
        push_cmd(hwnd, cmd)
    })
}

impl ISelectionItemProvider_Impl for FileItemProvider_Impl {
    fn Select(&self) -> Result<()> {
        queue_item_cmd(
            self.hwnd,
            self.gen_id,
            self.entry,
            UiaCmd::SelectItem {
                gen_id: self.gen_id,
                entry: self.entry,
            },
        )
    }

    fn AddToSelection(&self) -> Result<()> {
        queue_item_cmd(
            self.hwnd,
            self.gen_id,
            self.entry,
            UiaCmd::AddSelection {
                gen_id: self.gen_id,
                entry: self.entry,
            },
        )
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        queue_item_cmd(
            self.hwnd,
            self.gen_id,
            self.entry,
            UiaCmd::RemoveSelection {
                gen_id: self.gen_id,
                entry: self.entry,
            },
        )
    }

    fn IsSelected(&self) -> Result<BOOL> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                snap.item(self.gen_id, self.entry)
                    .map(|it| BOOL::from(it.selected))
                    .ok_or_else(err_not_available)
            })
        })
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        com_guard(|| {
            read(self.hwnd, |snap| {
                snap.item(self.gen_id, self.entry)
                    .ok_or_else(err_not_available)?;
                Ok(list_simple(self.hwnd))
            })
        })
    }
}
