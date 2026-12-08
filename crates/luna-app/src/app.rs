//! Main window state: navigation, selection, input and frame production.

use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

#[path = "actions.rs"]
mod actions;
#[path = "admin_ctl.rs"]
mod admin_ctl;
#[path = "app_init.rs"]
mod app_init;
pub use app_init::LaunchArgs;
#[path = "bench_ctl.rs"]
pub(crate) mod bench_ctl;
#[path = "chrome.rs"]
mod chrome;
#[path = "col_ctl.rs"]
mod col_ctl;
#[path = "confirm_ctl.rs"]
mod confirm_ctl;
#[path = "conflict_ctl.rs"]
mod conflict_ctl;
#[path = "ctxmenu_ctl.rs"]
mod ctxmenu_ctl;
#[path = "ctxmenu_sub.rs"]
mod ctxmenu_sub;
#[path = "dirsize_ctl.rs"]
mod dirsize_ctl;
#[path = "dnd_ctl.rs"]
mod dnd_ctl;
#[path = "drive_ctl.rs"]
mod drive_ctl;
#[path = "edit_ctl.rs"]
mod edit_ctl;
#[path = "extras_ctl.rs"]
mod extras_ctl;
#[path = "filter_ctl.rs"]
mod filter_ctl;
#[path = "folder_err_view.rs"]
mod folder_err_view;
#[path = "folder_prefs.rs"]
mod folder_prefs;
#[path = "git_ctl.rs"]
mod git_ctl;
#[path = "gpu_ctl.rs"]
mod gpu_ctl;
#[path = "host_impl.rs"]
mod host_impl;
#[path = "index_ctl.rs"]
mod index_ctl;
#[path = "input.rs"]
mod input;
#[path = "input_mouse.rs"]
mod input_mouse;
#[path = "launcher_ctl.rs"]
mod launcher_ctl;
#[path = "menu_corridor.rs"]
mod menu_corridor;
#[path = "menu_input.rs"]
mod menu_input;
#[path = "miller_ctl.rs"]
mod miller_ctl;
#[path = "miller_input.rs"]
mod miller_input;
#[path = "motion_ctl.rs"]
mod motion_ctl;
#[path = "mtp_ctl.rs"]
mod mtp_ctl;
#[path = "nav_hold.rs"]
mod nav_hold;
#[path = "pointer.rs"]
mod pointer;
#[path = "prefs_ctl.rs"]
mod prefs_ctl;
#[path = "preview_ctl.rs"]
mod preview_ctl;
#[path = "preview_drive_view.rs"]
mod preview_drive_view;
#[path = "quicklook_ctl.rs"]
mod quicklook_ctl;
#[path = "recycle_ctl.rs"]
mod recycle_ctl;
#[path = "reveal_ctl.rs"]
pub(crate) mod reveal_ctl;
#[path = "rubber.rs"]
mod rubber;
#[path = "scroll_pace.rs"]
mod scroll_pace;
#[path = "search.rs"]
mod search;
#[path = "session_ctl.rs"]
mod session_ctl;
#[path = "settings_apply.rs"]
mod settings_apply;
#[path = "settings_ctl.rs"]
mod settings_ctl;
#[path = "sidebar_ctl.rs"]
mod sidebar_ctl;
#[path = "split.rs"]
mod split;
#[path = "super_menu.rs"]
mod super_menu;
#[path = "system_ctl.rs"]
mod system_ctl;
#[path = "tab_drag.rs"]
mod tab_drag;
#[path = "tabs.rs"]
mod tabs;
#[path = "tag_ctl.rs"]
mod tag_ctl;
#[path = "tag_editor.rs"]
mod tag_editor;
#[path = "tag_ui.rs"]
mod tag_ui;
#[path = "tasks_ctl.rs"]
mod tasks_ctl;
#[path = "text_prompt.rs"]
mod text_prompt;
#[path = "thumb_ctl.rs"]
mod thumb_ctl;
#[path = "titlebar.rs"]
mod titlebar;
#[path = "tool_ctl.rs"]
mod tool_ctl;
#[path = "uia/mod.rs"]
mod uia;
#[path = "undo_ctl.rs"]
mod undo_ctl;
#[path = "view.rs"]
mod view;
#[path = "view2.rs"]
mod view2;
#[path = "watch_ctl.rs"]
mod watch_ctl;
#[path = "zip_ctl.rs"]
mod zip_ctl;

use crate::grid::GridGeom;
use crate::home::{self, HOME};
use crate::icons::IconCache;
use crate::layout::{hit_test, row_height_px, Button, Hit};
use crate::model::{DirModel, LoadState};
use crate::nav::History;
use crate::paint::{self, RowStyle};
use crate::scene::Scene;
use crate::selection::Selection;
use crate::sidebar;
use actions::{OpResult, Restore};
use luna_core::path;
use luna_core::places::{self, Drive, Place};
use luna_core::recent::RecentItem;
use luna_render::GpuDevice;
use luna_ui::host::{mouse_point, HostApp, WM_MOUSELEAVE};
use luna_ui::palette;
use luna_ui::theme::Fonts;
use luna_ui::viewport::{thumb_geometry, Viewport};
pub use tab_drag::parse_at;
use view::{row_style, sel_len};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN,
    VK_END, VK_ESCAPE, VK_F1, VK_F5, VK_F6, VK_HOME, VK_LEFT, VK_NEXT, VK_OEM_5, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, PostMessageW, SetTimer, SW_SHOWNORMAL, WM_APP, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_CHAR, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_SYSKEYDOWN, WM_TIMER, WM_XBUTTONUP,
};

/// Posted by listing workers when new results are queued.
const WM_LISTING: u32 = WM_APP + 1;
/// Posted by file-operation workers when an operation finished.
const WM_OPDONE: u32 = WM_APP + 2;
/// Posted when the recent-items worker finished.
const WM_RECENT: u32 = WM_APP + 3;
const WM_MBUTTONUP: u32 = 0x0208;
/// Posted when a preview load finished.
const WM_PREVIEW: u32 = WM_APP + 4;
/// Posted right after the first frame commits so non-essential startup runs off the critical path.
const WM_POST_FIRST_FRAME: u32 = WM_APP + 21;
const WHEEL_ROWS: f32 = 3.0;
const TYPE_RESET: Duration = Duration::from_millis(900);
const XBUTTON1: u16 = 1;
/// Mouse-message key-state flags (winuser.h).
const MK_SHIFT: usize = 0x0004;
const MK_CONTROL: usize = 0x0008;
/// `WM_DEVICECHANGE` (dbt.h): sent when drives are added or removed.
const WM_DEVICECHANGE: u32 = 0x0219;
const WM_SETTINGCHANGE: u32 = 0x001A;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_CONTEXTMENU: u32 = 0x007B;

pub struct App {
    hwnd: HWND,
    gpu: GpuDevice,
    gpu_monitor: isize,
    in_sizemove: bool,
    scene: Scene,
    fonts: Fonts,
    icons: IconCache,
    vp: Viewport,
    scroll_pace: scroll_pace::ScrollPace,
    model: DirModel,
    history: History,
    sel: Selection,
    hover: Option<usize>,
    drag_grab: Option<f32>,
    drag: dnd_ctl::DragState,
    edit: edit_ctl::EditState,
    watch: watch_ctl::Watching,
    prefs: prefs_ctl::Prefs,
    folder_prefs: folder_prefs::FolderPrefs,
    thumbs: thumb_ctl::Thumbs,
    /// Column edge being dragged.
    col_drag: Option<crate::columns::Col>,
    tab_drag: Option<tab_drag::TabDrag>,
    /// Luna's context menu while open.
    menu: Option<ctxmenu_ctl::MenuState>,
    undo_stack: undo_ctl::UndoStack,
    rubber: Option<rubber::Rubber>,
    launcher: Option<launcher_ctl::LauncherState>,
    /// A found update waiting for the user to install it.
    update_ready: Option<luna_core::update::Manifest>,
    /// The running check was automatic: only report a found update.
    update_quiet: bool,
    update_tx: Sender<system_ctl::UpdateMsg>,
    update_rx: Receiver<system_ctl::UpdateMsg>,
    last_tick: Option<Instant>,
    /// While a folder listing is on its way, the previous frame stays on screen (until data
    /// arrives or a short timeout), so navigating swaps the data instead of blinking empty.
    nav_hold: Option<Instant>,
    typed: String,
    typed_at: Instant,
    last_ctrl_tap: Option<Instant>,
    ctrl_alone: bool,
    dirty_list: bool,
    dirty_chrome: bool,
    dirty_toolbar: bool,
    dirty_header: bool,
    dirty_status: bool,
    dirty_preview: bool,
    dirty_tabs: bool,
    frame_dirty: bool,
    dirty_rows: Vec<usize>,
    first_frame_done: bool,
    initial_icons_waited: bool,
    open_launcher_arg: bool,
    shortcuts_open: bool,
    settings_open: bool,
    settings_tab: crate::settings_panel::SettingsTab,
    settings_scroll: f32,
    settings_hot: Option<crate::settings_panel::Choice>,
    pub(super) recording_hotkey: bool,
    pub(super) hotkey_msg: Option<String>,
    /// Background pane state in split view.
    split_other: Option<tabs::TabState>,
    split_refresh_other: bool,
    /// Draw the focus mark on the header (off while painting a pane going to the background).
    header_focus: bool,
    /// Parked tab states; the active slot is `None` (its state lives in the fields above).
    tabs: Vec<Option<tabs::TabState>>,
    active_tab: usize,
    closed: Vec<String>,
    tab_hot: Option<crate::tabstrip::TabHit>,
    tab_scroll_x: f32,
    titlebar: titlebar::TitlebarState,
    preview_open: bool,
    preview_hot: bool,
    preview_close_hot: bool,
    split_hot: bool,
    preview: luna_core::preview::Preview,
    preview_ui: crate::preview_ui_state::PreviewUiState,
    media_player: Option<crate::preview_media_ctl::MediaPlayer>,
    /// Path the pane currently describes.
    preview_for: Option<String>,
    preview_gen: u64,
    /// Folder-size count in progress for the preview pane.
    preview_cancel: Option<luna_core::CancelToken>,
    preview_tx: Sender<(u64, luna_core::preview::Preview)>,
    preview_rx: Receiver<(u64, luna_core::preview::Preview)>,
    /// Search box has keyboard focus.
    search_active: bool,
    view: crate::layout::View,
    status_hot: Option<crate::layout::View>,
    /// Hovered/pressed toolbar control.
    hot: paint::Hot,
    header_hot: Option<luna_core::sort::SortKey>,
    recent: Vec<RecentItem>,
    recent_tx: Sender<Vec<RecentItem>>,
    recent_rx: Receiver<Vec<RecentItem>>,
    places: Vec<Place>,
    drives: Vec<Drive>,
    side_items: Vec<sidebar::Item>,
    side_hover: Option<sidebar::SideHit>,
    /// Sidebar scroll offset in pixels.
    side_scroll: f32,
    /// Pinned sidebar folder being dragged to a new position.
    side_drag: Option<usize>,
    home_cards: Vec<home::Card>,
    home_sections: Vec<home::Section>,
    home_hover: Option<usize>,
    recycle: recycle_ctl::RecycleState,
    mtp: mtp_ctl::MtpState,
    view2: view2::View2State,
    motion: motion_ctl::MotionState,
    uia: uia::UiaTracker,
    ops_tx: Sender<OpResult>,
    ops_rx: Receiver<OpResult>,
    restore: Option<Restore>,
    initial_rect: Option<(i32, i32, i32, i32, bool)>,
    session_sync: session_ctl::SessionSync,
    power_notify: Option<windows::Win32::System::Power::HPOWERNOTIFY>,
    /// One-shot status message (operation result), cleared on navigation.
    flash: Option<String>,
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some(h) = self.power_notify.take() {
            // SAFETY: Unregisters power setting notification handle created in `App::new`.
            let _ = unsafe { windows::Win32::System::Power::UnregisterPowerSettingNotification(h) };
        }
        uia::disconnect_window(self.hwnd);
    }
}

impl App {
    /// Applies a selection change, repaints visible rows and optionally scrolls `reveal` into view.
    fn change_selection(
        &mut self,
        f: impl FnOnce(&mut Selection),
        reveal: Option<usize>,
    ) -> Result<()> {
        self.sel.grow(self.model.entries.len());
        f(&mut self.sel);
        let valid = self.scene.valid_rows();
        self.queue_vrow_range(valid);
        self.sync_auto_preview()?;
        self.update_preview();
        if crate::quicklook::is_open() && self.rubber.is_none() {
            self.schedule_quicklook();
        }
        if let Some(r) = reveal.and_then(|idx| self.row_of(idx)) {
            self.start_animation();
            self.vp.ensure_visible(r);
            self.note_scroll_changed();
        }
        self.dirty_chrome = true;
        self.request_frame_ok()
    }
}
