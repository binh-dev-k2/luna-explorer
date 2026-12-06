//! Minimal UI Automation integration for Luna's custom DirectComposition window.
//!
//! All COM providers live strictly on the UI thread (`ProviderOptions_UseComThreading`) and read
//! snapshots from `state.rs` without borrowing `App`. Pattern actions queue [`UiaCmd`] items and
//! post [`WM_UIA_CMD`] to mutate `App` outside COM callbacks.

mod controls;
mod list;
mod root;
mod snapshot;
mod state;
#[cfg(test)]
mod tests;

use std::ptr::null_mut;

use super::*;
use crate::layout::View;
use controls::edit_simple;
use list::{item_simple, list_simple};
use state::{
    mark_served, read, remove_window, store_snapshot, take_cmds, BtnId, EditId, FocusTarget,
    ItemSnap, UiaCmd,
};
use windows::core::BSTR;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, StructureChangeType_ChildrenInvalidated,
    UIA_AutomationFocusChangedEventId, UIA_NamePropertyId,
    UIA_SelectionItem_ElementSelectedEventId, UiaClientsAreListening, UiaRaiseAutomationEvent,
    UiaRaiseAutomationPropertyChangedEvent, UiaRaiseStructureChangedEvent,
    UiaReturnRawElementProvider, UiaRootObjectId,
};

pub(super) use state::WM_UIA_CMD;

/// Tracks the last published UIA snapshot so `sync_uia` raises events only on real transitions.
pub(super) struct UiaTracker {
    pub folder_gen: u64,
    initialized: bool,
    last_path: String,
    last_window_name: String,
    last_count: usize,
    last_view: View,
    last_filter: String,
    last_focus: Option<FocusTarget>,
    last_sel_sig: u64,
}

impl Default for UiaTracker {
    fn default() -> Self {
        Self {
            folder_gen: 1,
            initialized: false,
            last_path: String::new(),
            last_window_name: String::new(),
            last_count: 0,
            last_view: View::Details,
            last_filter: String::new(),
            last_focus: None,
            last_sel_sig: 0,
        }
    }
}

/// Cleans up thread-local UIA state and disconnects host references when the window closes.
pub(super) fn disconnect_window(hwnd: HWND) {
    if remove_window(hwnd) {
        // SAFETY: Passing NULL disconnects our server-side UIA provider for this destroyed HWND.
        let _ = unsafe {
            UiaReturnRawElementProvider(
                hwnd,
                WPARAM(0),
                LPARAM(0),
                None::<&IRawElementProviderSimple>,
            )
        };
    }
}

fn clients_listening() -> bool {
    // SAFETY: Query-only UI Automation call on the UI thread.
    unsafe { UiaClientsAreListening() }.as_bool()
}

/// Raises deferred UIA notifications after `host` has released its `App` `RefCell` borrow.
fn raise_uia_events(
    key: isize,
    name_change: Option<(String, String)>,
    structure: bool,
    selected: Option<(u64, usize)>,
    focus: Option<FocusTarget>,
    list_visible: bool,
) {
    if read(key, |_| Ok(())).is_err() {
        return;
    }
    if let Some((old_name, new_name)) = name_change {
        let win = root::window_simple(key);
        let old_var = VARIANT::from(BSTR::from(old_name.as_str()));
        let new_var = VARIANT::from(BSTR::from(new_name.as_str()));
        // SAFETY: Raises `UIA_NamePropertyId` change on our UI-thread window provider with no borrow held.
        let _ = unsafe {
            UiaRaiseAutomationPropertyChangedEvent(&win, UIA_NamePropertyId, &old_var, &new_var)
        };
    }
    if structure {
        let list = list_simple(key);
        // SAFETY: Neither `App` nor `STORES` is borrowed while notifying UI Automation.
        let _ = unsafe {
            UiaRaiseStructureChangedEvent(
                &list,
                StructureChangeType_ChildrenInvalidated,
                null_mut(),
                0,
            )
        };
    }
    if let Some((gen_id, entry)) = selected {
        let item = item_simple(key, gen_id, entry);
        // SAFETY: Raises selection event on a snapshot-backed ListItem provider with no borrow held.
        let _ = unsafe { UiaRaiseAutomationEvent(&item, UIA_SelectionItem_ElementSelectedEventId) };
    }
    if let Some(target_focus) = focus {
        let target = match target_focus {
            FocusTarget::Address => Some(edit_simple(key, EditId::Address)),
            FocusTarget::Search => Some(edit_simple(key, EditId::Search)),
            FocusTarget::ListItem { gen_id: g, entry } => Some(item_simple(key, g, entry)),
            FocusTarget::List if list_visible => Some(list_simple(key)),
            _ => None,
        };
        if let Some(el) = target {
            // SAFETY: Raises focus event for Narrator / UIA clients with no borrow held.
            let _ = unsafe { UiaRaiseAutomationEvent(&el, UIA_AutomationFocusChangedEventId) };
        }
    }
}

fn selection_signature(sel: &Selection, items: &[ItemSnap]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(0x0100_0000_01b3);
    };
    mix(&mut h, sel.count() as u64);
    mix(&mut h, sel.focus.map_or(u64::MAX, |i| i as u64));
    for it in items.iter().filter(|it| it.selected) {
        mix(&mut h, it.entry as u64);
    }
    h
}

impl App {
    /// Handles `WM_GETOBJECT` when `lparam == UiaRootObjectId`.
    pub(super) fn uia_wm_getobject(
        &mut self,
        hwnd: HWND,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        if lparam.0 as i32 != UiaRootObjectId {
            return None;
        }
        self.sync_uia_inner(true);
        mark_served(hwnd);
        let root = root::window_simple(hwnd.0 as isize);
        // SAFETY: Returns our UI-thread server-side UIA root provider to Windows.
        Some(unsafe { UiaReturnRawElementProvider(hwnd, wparam, lparam, &root) })
    }

    /// Updates the UIA snapshot and emits selection/focus/structure events when clients listen.
    pub(super) fn sync_uia(&mut self) {
        if clients_listening() {
            self.sync_uia_inner(false);
        }
    }

    fn sync_uia_inner(&mut self, force: bool) {
        let listening = clients_listening();
        if !force && !listening {
            return;
        }
        let filter = self
            .model
            .searching
            .as_deref()
            .unwrap_or(self.model.filter());
        let count = if self.is_columns_view() {
            self.view2
                .miller
                .active_col()
                .map_or(0, |c| c.model.entries.len())
        } else {
            self.model.entries.len()
        };
        let structure_changed = !self.uia.initialized
            || self.uia.last_path != self.model.path
            || self.uia.last_count != count
            || self.uia.last_view != self.view
            || self.uia.last_filter != filter;
        if structure_changed && self.uia.initialized {
            self.uia.folder_gen = self.uia.folder_gen.wrapping_add(1).max(1);
        }
        let snap = self.build_uia_snapshot(self.uia.folder_gen);
        let sel_sig = selection_signature(&self.sel, &snap.items);
        let focus = snap.focus;
        let selected_focus = snap
            .items
            .iter()
            .find(|it| it.focused && it.selected)
            .or_else(|| snap.items.iter().find(|it| it.selected))
            .map(|it| it.entry);
        let list_visible = snap.list_visible;
        let gen_id = snap.folder_gen;

        let was_init = self.uia.initialized;
        let name_change = (was_init && self.uia.last_window_name != snap.window_name)
            .then(|| (self.uia.last_window_name.clone(), snap.window_name.clone()));
        let sel_changed = was_init && sel_sig != self.uia.last_sel_sig;
        let focus_changed = was_init && self.uia.last_focus != Some(focus);
        self.uia.initialized = true;
        self.uia.last_path = self.model.path.clone();
        self.uia.last_window_name = snap.window_name.clone();
        self.uia.last_count = count;
        self.uia.last_view = self.view;
        self.uia.last_filter = filter.to_owned();
        self.uia.last_focus = Some(focus);
        self.uia.last_sel_sig = sel_sig;

        // Publish snapshot now and defer `UiaRaise*` until `host` releases its `App` borrow.
        store_snapshot(self.hwnd, snap);
        if !listening || !was_init {
            return;
        }
        let raise_struct = structure_changed && list_visible;
        let raise_sel = (sel_changed && list_visible)
            .then_some(selected_focus)
            .flatten()
            .map(|entry| (gen_id, entry));
        let raise_focus = focus_changed.then_some(focus);
        if name_change.is_some() || raise_struct || raise_sel.is_some() || raise_focus.is_some() {
            let key = self.hwnd.0 as isize;
            luna_ui::host::defer(Box::new(move || {
                raise_uia_events(
                    key,
                    name_change,
                    raise_struct,
                    raise_sel,
                    raise_focus,
                    list_visible,
                );
            }));
        }
    }

    /// Executes queued UI Automation commands safely on the UI thread outside COM callbacks.
    pub(super) fn drain_uia_commands(&mut self) -> Result<()> {
        let cmds = take_cmds(self.hwnd);
        if cmds.is_empty() {
            return Ok(());
        }
        for cmd in cmds {
            match cmd {
                UiaCmd::InvokeButton(BtnId::Toolbar(b)) => {
                    self.press(b);
                    self.render()?;
                }
                UiaCmd::InvokeButton(BtnId::Action(a)) => self.on_action(a)?,
                UiaCmd::SetAddress(text) => {
                    let _ = self.end_edit();
                    self.go_to_typed(&text);
                    self.render()?;
                }
                UiaCmd::SetSearch(text) => self.set_search_query(&text)?,
                UiaCmd::FocusEdit(EditId::Address) => self.start_address()?,
                UiaCmd::FocusEdit(EditId::Search) => {
                    let _ = self.end_edit();
                    self.focus_search(true);
                    self.render()?;
                }
                UiaCmd::FocusList => {
                    let _ = self.end_edit();
                    self.focus_search(false);
                    self.render()?;
                }
                UiaCmd::FocusItem { gen_id, entry } if gen_id == self.uia.folder_gen => {
                    let _ = self.end_edit();
                    self.focus_search(false);
                    if self.is_columns_view() {
                        self.select_in_active_col(entry);
                        self.render()?;
                    } else if entry < self.model.entries.len() {
                        self.change_selection(|s| s.focus = Some(entry), Some(entry))?;
                    }
                }
                UiaCmd::SelectItem { gen_id, entry } if gen_id == self.uia.folder_gen => {
                    if self.is_columns_view() {
                        self.select_in_active_col(entry);
                        self.render()?;
                    } else if entry < self.model.entries.len() {
                        self.change_selection(|s| s.click(entry), Some(entry))?;
                    }
                }
                UiaCmd::AddSelection { gen_id, entry }
                    if gen_id == self.uia.folder_gen
                        && !self.is_columns_view()
                        && entry < self.model.entries.len() =>
                {
                    self.change_selection(
                        |s| {
                            if !s.contains(entry) {
                                s.toggle(entry);
                            }
                        },
                        Some(entry),
                    )?;
                }
                UiaCmd::RemoveSelection { gen_id, entry }
                    if gen_id == self.uia.folder_gen
                        && !self.is_columns_view()
                        && entry < self.model.entries.len() =>
                {
                    self.change_selection(
                        |s| {
                            if s.contains(entry) {
                                s.toggle(entry);
                            }
                        },
                        None,
                    )?;
                }
                _ => {}
            }
        }
        self.sync_uia_inner(true);
        Ok(())
    }
}
