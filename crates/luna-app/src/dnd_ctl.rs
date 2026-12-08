//! Drag and drop: dragging rows out (to folders, the other pane, other apps) and accepting
//! drops onto folder rows, pane backgrounds, breadcrumbs, sidebar places and Home cards. The
//! actual copy/move/link is done by the shell (see `luna_core::dnd`).

use super::*;
use luna_core::dnd;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, KillTimer, SendMessageW, SetTimer, SM_CXDRAG, SM_CYDRAG,
};

/// Sent synchronously by the drop target with a `*mut DropQuery` in `lparam`.
pub(super) const WM_DROPQUERY: u32 = WM_APP + 5;
/// Posted after a drag we started ended, or after a drop onto us was handed to the shell.
pub(super) const WM_DROPPED: u32 = WM_APP + 6;
/// Posted after folders were dropped on the sidebar's pin zone.
pub(super) const WM_PINDROP: u32 = WM_APP + 9;
/// Timer id for the second refresh after a drop (shell copies run asynchronously).
pub(super) const DROP_REFRESH_TIMER: usize = 0x4C44;
const DROP_REFRESH_MS: u32 = 900;

#[derive(Default)]
pub(super) struct DragState {
    /// Mouse down on a row at `(x, y)`; becomes a drag once it moves past the system threshold.
    press: Option<(f32, f32)>,
    /// Click on an already selected row: applied on mouse up unless a drag started, so a
    /// multi-selection can be dragged as a whole.
    pending_click: Option<usize>,
    /// Folder row highlighted as the drop destination.
    pub drop_row: Option<usize>,
    registration: Option<dnd::DropRegistration>,
    /// Paths dropped on the pin zone, waiting for `WM_PINDROP`.
    pub pin_drop: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    /// Active in-app drag started from an MTP folder: `(device_id, items_segments)`.
    pub mtp_drag: Option<(String, Vec<Vec<String>>)>,
}

/// Question from the drop target: which folder is under `pt` (client pixels)?
pub(super) struct DropQuery {
    pub pt: Option<POINT>,
    pub dest: Option<String>,
}

impl App {
    /// Registers the window as an OLE drop target (needs `OleInitialize`).
    pub(super) fn register_drop_target(&mut self) {
        let hwnd = self.hwnd.0 as usize;
        let resolve: dnd::Resolver = Box::new(move |pt| {
            let mut q = DropQuery { pt, dest: None };
            // SAFETY: Same-thread synchronous send; `q` outlives the call.
            unsafe {
                SendMessageW(
                    HWND(hwnd as *mut c_void),
                    WM_DROPQUERY,
                    None,
                    Some(LPARAM(&raw mut q as isize)),
                )
            };
            q.dest
        });
        let dropped = Box::new(move || post(hwnd, WM_DROPPED));
        let inbox = self.drag.pin_drop.clone();
        let pinned = Box::new(move |paths: Vec<String>| {
            inbox.borrow_mut().extend(paths);
            post(hwnd, WM_PINDROP);
        });
        match dnd::register(self.hwnd, resolve, dropped, pinned) {
            Ok(r) => self.drag.registration = Some(r),
            Err(e) => self.flash = Some(format!("Drag and drop unavailable: {e}")),
        }
    }

    /// Mouse down on list row `row`. Returns `true` when the selection change waits for mouse up.
    pub(super) fn press_row(&mut self, x: f32, y: f32, row: Option<usize>, plain: bool) -> bool {
        self.drag.press = row.map(|_| (x, y));
        let defer_click = plain && row.is_some_and(|r| self.sel.contains(r));
        self.drag.pending_click = if defer_click { row } else { None };
        defer_click
    }

    /// Mouse up: a press that never became a drag acts as a normal click; MTP drags drop here.
    pub(super) fn release_row_at(&mut self, x: f32, y: f32) -> Result<()> {
        if let Some((dev_id, items)) = self.drag.mtp_drag.take() {
            // SAFETY: Releases capture acquired when internal MTP drag started.
            let _ = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture() };
            let (dest, _) = self.drop_destination(x, y)?;
            self.set_drop_row(None)?;
            if let Some(d) =
                dest.filter(|p| p != dnd::PIN_TARGET && !luna_core::wpd_path::is_mtp_path(p))
            {
                self.mtp_download_to_pc(dev_id, items, d);
                return self.request_frame_ok();
            }
            return Ok(());
        }
        self.drag.press = None;
        match self.drag.pending_click.take() {
            Some(r) => self.change_selection(|sel| sel.click(r), None),
            None => Ok(()),
        }
    }

    /// Starts an OLE drag once the pressed mouse moved far enough. Returns `true` when started.
    pub(super) fn maybe_start_drag(&mut self, x: f32, y: f32) -> bool {
        let Some((px, py)) = self.drag.press else {
            return false;
        };
        // SAFETY: Reads this thread's keyboard/mouse state.
        if unsafe { GetKeyState(i32::from(VK_LBUTTON.0)) } >= 0 {
            self.drag.press = None;
            return false;
        }
        // SAFETY: Plain metric queries.
        let (cx, cy) = unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
        if (x - px).abs() <= cx.max(2) as f32 && (y - py).abs() <= cy.max(2) as f32 {
            return false;
        }
        self.drag.press = None;
        self.drag.pending_click = None;
        let names: Vec<String> = self
            .sel
            .indices()
            .into_iter()
            .filter_map(|i| self.model.entries.get(i))
            .map(|e| e.name.clone())
            .collect();
        if names.is_empty() || self.is_home() || self.is_recycle() {
            return false;
        }
        let (dir, hwnd) = (self.model.path.clone(), self.hwnd.0 as usize);
        if let Some((dev_id, base)) = luna_core::wpd_path::parse_mtp_path(&dir) {
            let items: Vec<Vec<String>> = names
                .into_iter()
                .map(|n| {
                    let mut segs = base.clone();
                    segs.push(n);
                    segs
                })
                .collect();
            self.drag.mtp_drag = Some((dev_id, items));
            // SAFETY: Captures mouse in our window for in-app MTP-to-PC drag.
            unsafe { SetCapture(self.hwnd) };
            return true;
        }
        // The OLE drag loop dispatches messages back to us, so it runs after this message
        // returns, with the app unborrowed.
        luna_ui::host::defer(Box::new(move || {
            let owner = HWND(hwnd as *mut c_void);
            // The reported effect is unreliable (optimized moves say "none"), so always refresh;
            // a failed drag only means nothing changed.
            let _ = dnd::do_drag(owner, &dir, &names);
            post(hwnd, WM_DROPPED);
        }));
        true
    }

    /// Answers `WM_DROPQUERY`: picks the destination and highlights it.
    pub(super) fn on_drop_query(&mut self, lparam: LPARAM) -> Result<()> {
        // SAFETY: The drop target sends a pointer to a live `DropQuery` and waits for us.
        let q = unsafe { &mut *(lparam.0 as *mut DropQuery) };
        let Some(pt) = q.pt else {
            return self.set_drop_row(None);
        };
        let (x, y) = (pt.x as f32, pt.y as f32);
        let (dest, row) = self.drop_destination(x, y)?;
        q.dest = dest;
        self.set_drop_row(row)
    }

    pub(super) fn drop_destination(
        &mut self,
        x: f32,
        y: f32,
    ) -> Result<(Option<String>, Option<usize>)> {
        if self.overlay_open() {
            return Ok((None, None));
        }
        if self.in_pin_zone(x, y) {
            return Ok((Some(dnd::PIN_TARGET.to_owned()), None));
        }
        if let Some(sidebar::SideHit::Item(i)) = self.sidebar_hit(x, y) {
            let p = self.side_items[i].path.clone().filter(|p| {
                p != HOME && p != crate::recycle::RECYCLE_BIN && p != crate::recycle::NETWORK_SHELL
            });
            return Ok((p, None));
        }
        if let Some(i) = self.home_hit(x, y) {
            let card = &self.home_cards[i];
            let is_file = matches!(card.kind, home::CardKind::Recent { is_dir: false });
            return Ok(((!is_file).then(|| card.path.clone()), None));
        }
        // Hovering the other pane focuses it, so its rows become drop targets.
        if self.focus_pane_at(x, y)? {
            self.drag.drop_row = None;
        }
        if self.is_home() || self.is_recycle() {
            return Ok((None, None));
        }
        let here = Some(self.model.path.clone());
        Ok(match self.hit(x, y) {
            Hit::Crumb(i) => (self.scene.crumb_path(i).map(str::to_owned), None),
            Hit::Header(_) => (here, None),
            Hit::List => {
                let row = self.item_at(x, y - self.scene.list_top() as f32);
                match row.and_then(|r| self.model.entries.get(r).map(|e| (r, e))) {
                    Some((r, e)) if e.is_dir => {
                        (Some(path::join(&self.model.path, &e.name)), Some(r))
                    }
                    _ => (here, None),
                }
            }
            _ => (None, None),
        })
    }

    pub(super) fn set_drop_row(&mut self, row: Option<usize>) -> Result<()> {
        if row == self.drag.drop_row {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.drag.drop_row, row);
        let rows: Vec<usize> = [old, row].into_iter().flatten().collect();
        self.queue_row_repaint(&rows);
        Ok(())
    }

    /// A drop or drag finished: refresh both panes now and once more after the shell's
    /// asynchronous copy had time to land.
    pub(super) fn on_dropped(&mut self, again: bool) -> Result<()> {
        self.reload(None);
        if self.scene.split {
            self.focus_other()?;
            self.reload(None);
            self.focus_other()?;
        }
        // SAFETY: Timer on our own window; `again` is the one-shot follow-up.
        unsafe {
            if again {
                SetTimer(Some(self.hwnd), DROP_REFRESH_TIMER, DROP_REFRESH_MS, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), DROP_REFRESH_TIMER);
            }
        }
        self.request_frame_ok()
    }
}

fn post(hwnd: usize, msg: u32) {
    // SAFETY: Posting to our own window; failure only means it is gone.
    let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut c_void)), msg, WPARAM(0), LPARAM(0)) };
}
