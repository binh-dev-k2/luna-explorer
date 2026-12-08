//! Windows integration from Settings: default file manager, per-user install and updates.

use super::*;
use luna_core::install::Layout;
use luna_core::{autostart, default_fm, update};

/// Posted when a background update check or download finished.
pub(super) const WM_UPDATE: u32 = WM_APP + 10;
pub(super) const CLASSES: &str = r"Software\Classes";
pub(super) const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPAIR_PROMPT_KEY: &str = "repair_prompt_day";

/// Decides whether to show the missing-helper repair dialog (`force` bypasses the 1/day limit).
pub(super) fn should_prompt_repair(
    has_missing: bool,
    last_prompt_day: Option<&str>,
    today: &str,
    force: bool,
) -> bool {
    has_missing && (force || last_prompt_day != Some(today))
}

pub(super) enum UpdateMsg {
    UpToDate,
    Available(update::Manifest),
    Applied(String),
    Repaired(Vec<&'static str>),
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
    if !autostart_on() || autostart::is_resident_running() {
        return;
    }
    if let Some(exe) = autostart::default_launcher_exe() {
        autostart::start_resident(&exe);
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
        let fm_opts = self.fm_options(&exe);
        let r = if on {
            default_fm::enable_with_options(CLASSES, &exe, fm_opts)
        } else {
            default_fm::disable(CLASSES, Some(&exe))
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

    /// Registration options from Settings. "Show in folder" interception is switched back off
    /// (and saved) when another app already owns `Directory\shell\open`, which Luna never
    /// overwrites.
    fn fm_options(&mut self, exe: &str) -> default_fm::DefaultFmOptions {
        let mut d = crate::display::opts();
        if d.intercept_show_in_folder && default_fm::intercept_conflict(CLASSES, exe).is_some() {
            d.intercept_show_in_folder = false;
            crate::display::set(d);
            if let Err(e) = self.prefs.update(|s| d.store(s)) {
                self.say(format!("Couldn't save settings: {}", e.message()));
            } else {
                self.say(crate::i18n::ts(
                    "Another app already handles opening folders; 'Show in folder' was left alone",
                ));
            }
            self.dirty_chrome = true;
        }
        default_fm::DefaultFmOptions {
            intercept_show_in_folder: d.intercept_show_in_folder,
        }
    }

    pub(super) fn sync_default_fm_options(&mut self) {
        if default_fm_on() {
            if let Some(exe) = current_exe() {
                let fm_opts = self.fm_options(&exe);
                if !fm_opts.intercept_show_in_folder {
                    let _ = default_fm::clear_intercept(CLASSES, Some(&exe));
                }
                if let Err(e) = default_fm::enable_with_options(CLASSES, &exe, fm_opts) {
                    self.say(e.to_string());
                }
            }
        }
    }

    /// Removes all Luna shell integrations & autostart so Windows Explorer handles folders/Win+E cleanly.
    pub(super) fn restore_explorer(&mut self) {
        if let Err(e) = default_fm::disable(CLASSES, current_exe().as_deref()) {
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
            autostart::stop_resident(None);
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

    /// Prompts the user (without downloading silently, at most 1x/day at startup unless `force`)
    /// when installed `luna.exe` lacks helper exes.
    pub(super) fn check_missing_helpers(&mut self, force: bool) {
        if !installed_here() {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let missing = update::missing_helpers(&exe);
        if missing.is_empty() {
            return;
        }
        let day = today().to_string();
        let last = self.prefs.get(REPAIR_PROMPT_KEY);
        if !should_prompt_repair(true, last.as_deref(), &day, force) {
            return;
        }
        let _ = self.prefs.update(|s| s.set(REPAIR_PROMPT_KEY, &day));
        self.open_confirm_repair(&missing);
    }

    pub(super) fn repair_helpers_clicked(&mut self) {
        self.say(crate::i18n::ts("Downloading the update\u{2026}"));
        self.run_update_worker(UpdateTask::Repair);
    }

    /// "Updates" chip: install a ready update, offer helper repair if needed, or check GitHub.
    pub(super) fn update_clicked(&mut self) {
        if let Some(m) = self.update_ready.take() {
            self.say(crate::i18n::ts("Downloading the update\u{2026}"));
            self.run_update_worker(UpdateTask::Apply(m));
        } else if installed_here()
            && std::env::current_exe()
                .ok()
                .is_some_and(|p| !update::missing_helpers(&p).is_empty())
        {
            self.check_missing_helpers(true);
        } else {
            self.say(crate::i18n::ts("Checking for updates\u{2026}"));
            self.run_update_worker(UpdateTask::Check);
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
            self.run_update_worker(UpdateTask::Check);
        }
    }

    fn run_update_worker(&mut self, task: UpdateTask) {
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
            let msg = match task {
                UpdateTask::Apply(m) => {
                    match std::env::current_exe().map(|exe| update::apply(&m, &exe)) {
                        Ok(Ok(())) => UpdateMsg::Applied(m.version),
                        Ok(Err(e)) => UpdateMsg::Failed(e.to_string()),
                        Err(e) => UpdateMsg::Failed(e.to_string()),
                    }
                }
                UpdateTask::Repair => match std::env::current_exe().map(|exe| {
                    update::repair_helpers(&update::version_manifest_url(VERSION), VERSION, &exe)
                }) {
                    Ok(Ok(added)) => UpdateMsg::Repaired(added),
                    Ok(Err(e)) => UpdateMsg::Failed(e.to_string()),
                    Err(e) => UpdateMsg::Failed(e.to_string()),
                },
                UpdateTask::Check => match update::check(update::MANIFEST_URL, VERSION) {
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
                UpdateMsg::Repaired(added) => {
                    ensure_resident_running();
                    self.say(crate::i18n::helpers_repaired(&added.join(", ")));
                }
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
        self.request_frame_ok()
    }
}

enum UpdateTask {
    Check,
    Apply(update::Manifest),
    Repair,
}

#[cfg(test)]
mod tests {
    use super::should_prompt_repair;

    #[test]
    fn repair_prompt_is_limited_to_once_per_day_unless_forced() {
        assert!(!should_prompt_repair(false, None, "20000", false));
        assert!(!should_prompt_repair(false, None, "20000", true));
        assert!(should_prompt_repair(true, None, "20000", false));
        assert!(!should_prompt_repair(true, Some("20000"), "20000", false));
        assert!(should_prompt_repair(true, Some("19999"), "20000", false));
        assert!(should_prompt_repair(true, Some("20000"), "20000", true));
    }
}
