//! Tab dragging: move a tab along the strip to reorder it, or drop it well outside the window
//! to open it in a new window. Also Ctrl+N (new window).

use super::*;
use crate::tabstrip;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
};

/// Movement before a press on a tab becomes a drag.
const DRAG_START_DIP: f32 = 6.0;
/// How far outside the window a tab must be dropped to tear off.
const TEAR_OFF_DIP: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TabDrag {
    index: usize,
    start_x: f32,
    moved: bool,
    /// Pointer is far enough outside the window that a drop opens a new window.
    outside: bool,
}

/// Where a tab moving from `from` to `to` leaves the active tab.
fn active_after_move(active: usize, from: usize, to: usize) -> usize {
    if active == from {
        to
    } else if from < active && active <= to {
        active - 1
    } else if to <= active && active < from {
        active + 1
    } else {
        active
    }
}

impl App {
    /// Mouse down on a tab (after it was activated).
    pub(super) fn press_tab(&mut self, index: usize, x: f32) {
        self.tab_drag = Some(TabDrag {
            index,
            start_x: x,
            moved: false,
            outside: false,
        });
        // SAFETY: Capture the mouse for our window during a possible drag.
        unsafe { SetCapture(self.hwnd) };
    }

    /// Mouse move with a tab pressed. Returns `false` when no tab is pressed.
    pub(super) fn tab_drag_to(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(mut d) = self.tab_drag else {
            return Ok(false);
        };
        let s = self.scene.scale;
        if !d.moved && (x - d.start_x).abs() < DRAG_START_DIP * s {
            return Ok(true);
        }
        d.moved = true;
        let (w, h) = (self.scene.width as f32, self.scene.height as f32);
        let margin = TEAR_OFF_DIP * s;
        d.outside =
            self.tabs.len() > 1 && (y < -margin || y > h + margin || x < -margin || x > w + margin);
        let strip = tabstrip::layout_scrolled(self.tabs.len(), w, s, self.tab_scroll_x);
        let target = strip
            .tabs
            .iter()
            .position(|&(a, b)| x >= a && x < b)
            .unwrap_or(if x < d.start_x {
                0
            } else {
                self.tabs.len() - 1
            });
        if !d.outside && target != d.index {
            let slot = self.tabs.remove(d.index);
            self.tabs.insert(target, slot);
            self.active_tab = active_after_move(self.active_tab, d.index, target);
            d.index = target;
            self.dirty_tabs = true;
            self.request_frame();
        }
        self.tab_drag = Some(d);
        Ok(true)
    }

    /// Mouse up: end the drag; a drop outside tears the tab off into a new window.
    pub(super) fn end_tab_drag(&mut self) -> Result<bool> {
        let Some(d) = self.tab_drag.take() else {
            return Ok(false);
        };
        // SAFETY: Releasing our own capture.
        let _ = unsafe { ReleaseCapture() };
        if d.outside && self.tabs.len() > 1 {
            let path = self.tab_path(d.index);
            let mut at = POINT::default();
            // SAFETY: Reads the cursor position into a local.
            let at = unsafe { GetCursorPos(&raw mut at) }.ok().map(|()| at);
            self.open_window_at(&path, at);
            self.close_tab(d.index)?;
            self.request_frame();
        }
        Ok(true)
    }

    /// Ctrl+N: a new window on the current folder.
    pub(super) fn new_window(&mut self) -> Result<()> {
        let path = self.model.path.clone();
        self.open_window_at(&path, None);
        Ok(())
    }

    /// Starts another Luna process showing `path` (Home when it is the Home page), optionally
    /// with its tab strip under screen point `at`.
    pub(super) fn open_window_at(&mut self, path: &str, at: Option<POINT>) {
        let spawned = std::env::current_exe().and_then(|exe| {
            let mut cmd = std::process::Command::new(exe);
            if path != HOME {
                cmd.arg(path);
            }
            if let Some(p) = at {
                cmd.arg(format!("--at={},{}", p.x, p.y));
            }
            cmd.spawn()
        });
        if let Err(e) = spawned {
            self.flash = Some(format!("Couldn't open a new window: {e}"));
            self.dirty_status = true;
        }
    }
}

/// Moves a new window so the pointer at screen point `at` sits on its tab strip.
pub(super) fn place_window(hwnd: HWND, at: Option<(i32, i32)>, scale: f32) {
    let Some((x, y)) = at else { return };
    // Half the tab strip height (custom borderless frame), so the pointer lands on the tab.
    let (dx, dy) = ((120.0 * scale) as i32, (19.0 * scale) as i32);
    // SAFETY: Repositioning our own top-level window; size and z-order are kept.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            None,
            x - dx,
            y - dy,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
}

/// `--at=X,Y` from the command line.
pub fn parse_at(arg: &str) -> Option<(i32, i32)> {
    let (x, y) = arg.strip_prefix("--at=")?.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::{active_after_move, parse_at};

    #[test]
    fn parses_window_position() {
        assert_eq!(parse_at("--at=100,-20"), Some((100, -20)));
        assert_eq!(parse_at("--at=x,1"), None);
        assert_eq!(parse_at("D:\\x"), None);
    }

    #[test]
    fn active_tab_follows_moves() {
        assert_eq!(active_after_move(1, 1, 3), 3, "dragged tab itself");
        assert_eq!(active_after_move(2, 0, 3), 1, "shifts left");
        assert_eq!(active_after_move(1, 3, 0), 2, "shifts right");
        assert_eq!(active_after_move(4, 0, 2), 4, "unaffected");
    }
}
