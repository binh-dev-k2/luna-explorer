//! Drag and drop through the shell, exactly like Explorer: dragging hands other apps a real
//! shell data object (files, drag image, Shift/Ctrl/Alt for move/copy/link), and drops are
//! forwarded to the shell drop target of the folder under the cursor, so copy/move/link,
//! progress, conflicts and undo all come from the system copy engine.
//!
//! Requires `OleInitialize` on the UI thread.

use std::cell::RefCell;

use crate::shellmenu::ui_object;
use crate::CoreError;
use windows::core::{implement, Ref, Result as WinResult};
use windows::Win32::Foundation::{HWND, POINT, POINTL};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{
    CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP,
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{CLSID_DragDropHelper, IDropTargetHelper, SHDoDragDrop, HDROP};

/// What a [`Resolver`] returns for "pin the dragged folders" instead of a folder path.
pub const PIN_TARGET: &str = "\u{1}pin";
/// Prefix passed through the drop notification callback for an MTP upload target.
pub const MTP_DROP_PREFIX: &str = "\u{1}mtp:";

/// File system paths carried by a data object (`CF_HDROP`), empty when it has none.
fn paths_of(data: &IDataObject) -> Vec<String> {
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: Asking the source for an HDROP; the medium is released below.
    let Ok(mut medium) = (unsafe { data.GetData(&raw const fmt) }) else {
        return Vec::new();
    };
    // SAFETY: TYMED_HGLOBAL was requested, so the union holds an HGLOBAL with a DROPFILES block.
    let paths = unsafe { crate::clipboard::read_hdrop(HDROP(medium.u.hGlobal.0)) };
    // SAFETY: Releases the medium GetData handed us, once.
    unsafe { ReleaseStgMedium(&raw mut medium) };
    paths
}

/// Maps a client point to the folder a drop there goes into; `None` point = drag left/ended.
pub type Resolver = Box<dyn Fn(Option<POINT>) -> Option<String>>;

thread_local! {
    /// Paths being dragged out of this window (to refuse dropping a folder into itself).
    static SOURCE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Drags `names` (inside `dir`) with the shell's drag image and default drop source. Blocks in
/// the OLE drag loop (messages keep flowing) and returns the effect the target performed.
pub fn do_drag(owner: HWND, dir: &str, names: &[String]) -> Result<DROPEFFECT, CoreError> {
    let paths: Vec<String> = names.iter().map(|n| crate::path::join(dir, n)).collect();
    let data: IDataObject = ui_object(owner, &paths)?;
    SOURCE.with(|s| *s.borrow_mut() = paths);
    let allowed = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
    // SAFETY: Modal OLE drag loop on the UI thread with a live shell data object.
    let result = unsafe { SHDoDragDrop(Some(owner), &data, None, allowed) };
    SOURCE.with(|s| s.borrow_mut().clear());
    result.map_err(|e| CoreError::Win32 {
        code: e.code().0 as u32,
        path: dir.to_owned(),
    })
}

/// `true` when dropping the current drag into `target` would be a no-op or recursive: the
/// items' own folder, one of the dragged folders, or a folder inside one.
pub fn is_self_drop(target: &str, sources: &[String]) -> bool {
    let t = target.trim_end_matches('\\').to_lowercase();
    sources.iter().any(|src| {
        let s = src.trim_end_matches('\\').to_lowercase();
        let parent = crate::path::parent(src).map(|p| p.trim_end_matches('\\').to_lowercase());
        t == s || t.starts_with(&format!("{s}\\")) || parent.as_deref() == Some(t.as_str())
    })
}

/// Keeps the window registered as a drop target; revokes on drop.
pub struct DropRegistration(HWND);

impl Drop for DropRegistration {
    fn drop(&mut self) {
        // SAFETY: Revokes the registration made in `register` for the same window.
        let _ = unsafe { RevokeDragDrop(self.0) };
    }
}

/// Registers `hwnd` as a drop target. `resolve` picks the destination folder under the cursor;
/// `dropped` runs after a drop was handed to the shell (refresh views there).
pub fn register(
    hwnd: HWND,
    resolve: Resolver,
    dropped: Box<dyn Fn()>,
    pinned: Box<dyn Fn(Vec<String>)>,
) -> Result<DropRegistration, CoreError> {
    let target: IDropTarget = Target {
        hwnd,
        resolve,
        dropped,
        pinned,
        state: RefCell::new(State::default()),
    }
    .into();
    // SAFETY: Our window and a live COM drop target; OLE keeps its own reference.
    unsafe { RegisterDragDrop(hwnd, &target) }.map_err(|e| CoreError::Win32 {
        code: e.code().0 as u32,
        path: "RegisterDragDrop".to_owned(),
    })?;
    Ok(DropRegistration(hwnd))
}

#[derive(Default)]
struct State {
    data: Option<IDataObject>,
    /// Folder under the cursor and its shell drop target.
    current: Option<(String, IDropTarget)>,
    /// Pointer is over the pin zone: a drop pins folders instead of moving files.
    pin: bool,
    /// Virtual MTP destination when hovering PC files over a portable device folder.
    mtp_dest: Option<String>,
    /// Optional shell drag-image helper, created lazily on first `DragEnter`.
    helper: Option<IDropTargetHelper>,
    helper_init: bool,
}

#[implement(IDropTarget)]
struct Target {
    hwnd: HWND,
    resolve: Resolver,
    dropped: Box<dyn Fn()>,
    pinned: Box<dyn Fn(Vec<String>)>,
    state: RefCell<State>,
}

impl Target {
    fn helper(&self) -> Option<IDropTargetHelper> {
        let mut st = self.state.borrow_mut();
        if !st.helper_init {
            st.helper_init = true;
            // SAFETY: Creating the in-process shell drag-image helper lazily on first drag-over.
            st.helper =
                unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok();
        }
        st.helper.clone()
    }

    fn client(&self, pt: &POINTL) -> POINT {
        let mut p = POINT { x: pt.x, y: pt.y };
        // SAFETY: Converting a local point for our own window.
        let _ = unsafe { ScreenToClient(self.hwnd, &raw mut p) };
        p
    }

    /// Destination folder under `pt`, minus no-op/recursive drops of our own drag.
    fn destination(&self, pt: &POINTL) -> Option<String> {
        let dest = (self.resolve)(Some(self.client(pt)))?;
        let refused = SOURCE.with(|s| is_self_drop(&dest, &s.borrow()));
        (!refused).then_some(dest)
    }

    fn leave_current(&self) {
        let old = self.state.borrow_mut().current.take();
        if let Some((_, t)) = old {
            // SAFETY: Balances the DragEnter sent to this shell target.
            let _ = unsafe { t.DragLeave() };
        }
    }

    /// Moves the hover to the folder under `pt` and forwards DragEnter/DragOver to it.
    fn track(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) {
        // SAFETY: OLE passes a valid in/out effect pointer.
        let allowed = unsafe { *effect };
        let dest = self.destination(pt);
        let pin = dest.as_deref() == Some(PIN_TARGET);
        self.state.borrow_mut().pin = pin;
        if pin {
            // Pinning only links: the source must never delete anything.
            self.leave_current();
            let out = if allowed & DROPEFFECT_LINK != DROPEFFECT_NONE {
                DROPEFFECT_LINK
            } else {
                allowed & DROPEFFECT_COPY
            };
            // SAFETY: Writing the result back through OLE's pointer.
            unsafe { *effect = out };
            return;
        }
        let mtp = dest
            .as_ref()
            .filter(|d| crate::wpd_path::is_mtp_path(d))
            .cloned();
        if let Some(d) = mtp {
            self.leave_current();
            {
                let mut st = self.state.borrow_mut();
                st.mtp_dest = Some(d);
            }
            let out = if allowed & DROPEFFECT_COPY != DROPEFFECT_NONE {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            };
            // SAFETY: Writing the result back through OLE's pointer.
            unsafe { *effect = out };
            return;
        }
        self.state.borrow_mut().mtp_dest = None;
        let same = {
            let st = self.state.borrow();
            match (&st.current, &dest) {
                (Some((cur, _)), Some(d)) => cur.eq_ignore_ascii_case(d),
                (None, None) => true,
                _ => false,
            }
        };
        let mut out = DROPEFFECT_NONE;
        if same {
            let cur = self.state.borrow().current.as_ref().map(|(_, t)| t.clone());
            if let Some(t) = cur {
                out = allowed;
                // SAFETY: Forwarding to the shell target that received DragEnter.
                if unsafe { t.DragOver(keys, *pt, &raw mut out) }.is_err() {
                    out = DROPEFFECT_NONE;
                }
            }
        } else {
            self.leave_current();
            let data = self.state.borrow().data.clone();
            let entered = dest.zip(data).and_then(|(d, data)| {
                let t: IDropTarget = ui_object(self.hwnd, std::slice::from_ref(&d)).ok()?;
                out = allowed;
                // SAFETY: First call on this shell target for the current drag.
                unsafe { t.DragEnter(&data, keys, *pt, &raw mut out) }.ok()?;
                Some((d, t))
            });
            if entered.is_none() {
                out = DROPEFFECT_NONE;
            }
            self.state.borrow_mut().current = entered;
        }
        // SAFETY: Writing the result back through OLE's pointer.
        unsafe { *effect = out };
    }

    fn reset(&self) {
        self.leave_current();
        self.state.borrow_mut().pin = false;
        self.state.borrow_mut().mtp_dest = None;
        self.state.borrow_mut().data = None;
        (self.resolve)(None);
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let data = pdataobj.ok()?.clone();
        if let Some(h) = self.helper() {
            let p = POINT { x: pt.x, y: pt.y };
            // SAFETY: Shows the source's drag image over our window.
            let _ = unsafe { h.DragEnter(self.hwnd, &data, &raw const p, *pdweffect) };
        }
        self.state.borrow_mut().data = Some(data);
        self.track(grfkeystate, pt, pdweffect);
        Ok(())
    }

    fn DragOver(
        &self,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        self.track(grfkeystate, pt, pdweffect);
        if let Some(h) = self.helper() {
            let p = POINT { x: pt.x, y: pt.y };
            // SAFETY: Moves the drag image; `pdweffect` was just written by `track`.
            let _ = unsafe { h.DragOver(&raw const p, *pdweffect) };
        }
        Ok(())
    }

    fn DragLeave(&self) -> WinResult<()> {
        if let Some(h) = self.helper() {
            // SAFETY: Hides the drag image.
            let _ = unsafe { h.DragLeave() };
        }
        self.reset();
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let data = pdataobj.ok()?.clone();
        // Make sure the target under the drop point received DragEnter.
        let mut probe = unsafe { *pdweffect };
        self.track(grfkeystate, pt, &raw mut probe);
        if let Some(h) = self.helper() {
            let p = POINT { x: pt.x, y: pt.y };
            // SAFETY: Ends the drag image.
            let _ = unsafe { h.Drop(&data, &raw const p, probe) };
        }
        if self.state.borrow().pin {
            let paths = paths_of(&data);
            self.reset();
            // SAFETY: Writing the result back through OLE's pointer.
            unsafe { *pdweffect = DROPEFFECT_LINK };
            (self.pinned)(paths);
            return Ok(());
        }
        if let Some(dest) = self.state.borrow_mut().mtp_dest.take() {
            let mut paths = paths_of(&data);
            self.reset();
            // SAFETY: Writing the result back through OLE's pointer.
            unsafe { *pdweffect = DROPEFFECT_COPY };
            if !paths.is_empty() {
                let mut msg = Vec::with_capacity(paths.len() + 1);
                msg.push(format!("{MTP_DROP_PREFIX}{dest}"));
                msg.append(&mut paths);
                (self.pinned)(msg);
            }
            return Ok(());
        }
        let current = self.state.borrow_mut().current.take();
        let mut out = DROPEFFECT_NONE;
        if let Some((_, t)) = &current {
            // SAFETY: OLE's allowed effects go to the shell target, which performs the drop.
            out = unsafe { *pdweffect };
            if unsafe { t.Drop(&data, grfkeystate, *pt, &raw mut out) }.is_err() {
                out = DROPEFFECT_NONE;
            }
        }
        // SAFETY: Writing the result back through OLE's pointer.
        unsafe { *pdweffect = out };
        let handed_over = current.is_some();
        self.reset();
        // Optimized moves report DROPEFFECT_NONE even though files moved, so refresh whenever a
        // shell target took the drop.
        if handed_over {
            (self.dropped)();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::is_self_drop;

    #[test]
    fn refuses_drops_into_own_folder_or_into_itself() {
        let src = vec![r"C:\a\b".to_owned(), r"C:\a\c.txt".to_owned()];
        assert!(is_self_drop(r"C:\a", &src), "own folder");
        assert!(is_self_drop(r"c:\A\", &src), "case and trailing slash");
        assert!(is_self_drop(r"C:\a\b", &src), "onto itself");
        assert!(is_self_drop(r"C:\a\b\deep", &src), "into its own subfolder");
        assert!(
            !is_self_drop(r"C:\a\bb", &src),
            "sibling with shared prefix"
        );
        assert!(!is_self_drop(r"D:\x", &src), "elsewhere");
        assert!(!is_self_drop(r"D:\x", &[]), "not our drag");
    }
}
