//! Windows integration from Settings: default file manager, per-user install and updates.

use super::*;
use luna_core::install::Layout;
use luna_core::{autostart, default_fm, update};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, WM_CLOSE};

/// Posted when a background update check or download finished.
pub(super) const WM_UPDATE: u32 = WM_APP + 10;
pub(super) const CLASSES: &str = r"Software\Classes";
pub(super) const VERSION: &str = env!("CARGO_PKG_VERSION");

pub(super) enum UpdateMsg {
    UpToDate,
    Available(update::Manifest),
    Applied(String),
    /// The release page or its manifest couldn't be read.
    CheckFailed,
    Failed(String),
}

fn current_exe() -> Option<String> {
    std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

/// Registry/disk state shown in Settings.
pub(super) fn default_fm_on() -> bool {
    current_exe().is_some_and(|exe| default_fm::is_enabled(CLASSES, &exe))
}

pub(super) fn installed_here() -> bool {
    let exe = std::env::current_exe().ok();
    Layout::user()
        .zip(exe)
        .is_some_and(|(l, exe)| l.is_installed_exe(&exe))
}

pub(super) fn autostart_on() -> bool {
    autostart::default_launcher_exe()
        .is_some_and(|exe| autostart::is_enabled(autostart::RUN_KEY, &exe))
}

/// Ensures the lightweight resident hotkey helper is active when the user opted into Start with Windows.
pub(super) fn ensure_resident_running() {
    if !autostart_on() {
        return;
    }
    // SAFETY: Checks whether the single-instance message window is already active.
    let alive = unsafe { FindWindowW(w!("LunaLauncherResident"), PCWSTR::null()) }
        .is_ok_and(|h| !h.is_invalid());
    if !alive {
        if let Some(exe) = autostart::default_launcher_exe().filter(|p| p.is_file()) {
            let _ = std::process::Command::new(exe).spawn();
        }
    }
}

/// Day number for "check once a day".
fn today() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400)
}

impl App {
    fn say(&mut self, msg: impl Into<String>) {
        self.flash = Some(msg.into());
        self.dirty_status = true;
    }

    pub(super) fn set_default_fm(&mut self, on: bool) {
        let Some(exe) = current_exe() else { return };
        let r = if on {
            default_fm::enable(CLASSES, &exe)
        } else {
            default_fm::disable(CLASSES)
        };
        match r {
            Err(e) => self.say(e.to_string()),
            Ok(()) if on && !installed_here() => {
                self.say(crate::i18n::ts(
                    "Folders now open in Luna (install it so this keeps working)",
                ));
            }
            Ok(()) if on => self.say(crate::i18n::ts("Folders and Win+E now open in Luna")),
            Ok(()) => self.say(crate::i18n::ts("Explorer is the file manager again")),
        }
    }

    /// Removes all Luna shell integrations & autostart so Windows Explorer handles folders/Win+E cleanly.
    pub(super) fn restore_explorer(&mut self) {
        if let Err(e) = default_fm::disable(CLASSES) {
            self.say(e.to_string());
            return;
        }
        self.set_autostart(false);
        self.say(crate::i18n::ts("Windows Explorer restored"));
    }

    pub(super) fn map_network_drive(&mut self) {
        match luna_core::netdrive::map_network_drive(Some(self.hwnd)) {
            Ok(true) => {
                self.drives = luna_core::places::drives();
                self.rebuild_sidebar();
                self.dirty_chrome = true;
            }
            Ok(false) => {}
            Err(e) => self.say(e.to_string()),
        }
    }

    pub(super) fn set_autostart(&mut self, on: bool) {
        let Some(exe) = autostart::default_launcher_exe() else {
            return;
        };
        if let Err(e) = autostart::set_enabled(autostart::RUN_KEY, &exe, on) {
            self.say(e.to_string());
            return;
        }
        if on {
            ensure_resident_running();
            self.say(crate::i18n::ts("Start with Windows enabled"));
        } else {
            // SAFETY: Sends a graceful shutdown `WM_CLOSE` to our resident hotkey daemon if running.
            if let Ok(hwnd) = unsafe { FindWindowW(w!("LunaLauncherResident"), PCWSTR::null()) } {
                if !hwnd.is_invalid() {
                    // SAFETY: `hwnd` is our own `HWND_MESSAGE` resident window.
                    let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
            }
            self.say(crate::i18n::ts("Start with Windows disabled"));
        }
    }

    pub(super) fn install_app(&mut self) {
        let (Some(layout), Ok(src)) = (Layout::user(), std::env::current_exe()) else {
            return;
        };
        if layout.is_installed_exe(&src) {
            self.say(crate::i18n::ts("Luna is installed"));
            return;
        }
        let was_default = default_fm_on();
        match luna_core::install::install(&src, &layout, VERSION) {
            Err(e) => self.say(e.to_string()),
            Ok(exe) => {
                if was_default {
                    // Keep "open folders in Luna" pointing at the installed copy.
                    let _ = default_fm::enable(CLASSES, &exe.to_string_lossy());
                }
                self.say(crate::i18n::installed_to(&layout.dir.to_string_lossy()));
            }
        }
    }

    /// "Updates" chip: check, or install a found update.
    pub(super) fn update_clicked(&mut self) {
        if let Some(m) = self.update_ready.take() {
            self.say(crate::i18n::ts("Downloading the update\u{2026}"));
            self.update_in_background(Some(m));
        } else {
            self.say(crate::i18n::ts("Checking for updates\u{2026}"));
            self.update_in_background(None);
        }
    }

    /// Once a day, installed copies look for an update quietly.
    pub(super) fn auto_check_updates(&mut self) {
        if !installed_here() {
            return;
        }
        let day = today().to_string();
        let mut due = false;
        let _ = self.prefs.update(|s| {
            due = s.get("update_checked") != Some(day.as_str());
            s.set("update_checked", &day);
        });
        if due {
            self.update_quiet = true;
            self.update_in_background(None);
        }
    }

    fn update_in_background(&mut self, apply: Option<update::Manifest>) {
        let tx = self.update_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: URL monikers need COM on this worker.
            let _ = unsafe {
                windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                )
            };
            let msg = match apply {
                Some(m) => match std::env::current_exe().map(|exe| update::apply(&m, &exe)) {
                    Ok(Ok(())) => UpdateMsg::Applied(m.version),
                    Ok(Err(e)) => UpdateMsg::Failed(e.to_string()),
                    Err(e) => UpdateMsg::Failed(e.to_string()),
                },
                None => match update::check(update::MANIFEST_URL, VERSION) {
                    Ok(Some(m)) => UpdateMsg::Available(m),
                    Ok(None) => UpdateMsg::UpToDate,
                    Err(_) => UpdateMsg::CheckFailed,
                },
            };
            // A closed receiver only means the window is gone.
            let _ = tx.send(msg);
            // SAFETY: Posting to our window from a worker.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut c_void)),
                    WM_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }

    /// `WM_UPDATE`.
    pub(super) fn on_update(&mut self) -> Result<()> {
        let quiet = std::mem::take(&mut self.update_quiet);
        while let Ok(msg) = self.update_rx.try_recv() {
            match msg {
                UpdateMsg::UpToDate if quiet => {}
                UpdateMsg::UpToDate => self.say(crate::i18n::ts("Luna is up to date")),
                UpdateMsg::Available(m) => {
                    self.say(crate::i18n::update_available(&m.version));
                    self.update_ready = Some(m);
                }
                UpdateMsg::Applied(v) => self.say(crate::i18n::updated_to(&v)),
                UpdateMsg::CheckFailed if quiet => {}
                UpdateMsg::CheckFailed => {
                    self.say(crate::i18n::ts(
                        "Couldn't check for updates (no release published yet?)",
                    ));
                }
                UpdateMsg::Failed(_) if quiet => {}
                UpdateMsg::Failed(e) => self.say(crate::i18n::update_failed(&e)),
            }
        }
        self.render()
    }
}
