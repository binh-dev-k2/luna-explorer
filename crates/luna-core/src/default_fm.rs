//! Making Luna the default file manager for this user only (HKCU, reversible): folders and
//! drives open in Luna, and Win+E opens Luna's Home. Special shell folders (Recycle Bin,
//! Control Panel) keep opening in Explorer.

use std::path::Path;

use crate::winreg;
use crate::CoreError;

/// Explorer's "This PC / Home" object, whose `opennewwindow` verb Win+E runs.
const WIN_E_CLSID: &str = "{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
const VERB: &str = "luna";
const INTERCEPT_SUBS: [&str; 2] = [r"Directory\shell\explore", r"Directory\shell\open"];

fn classes(base: &str, rest: &str) -> String {
    format!(r"{base}\{rest}")
}

/// Extended per-user HKCU registration options.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DefaultFmOptions {
    pub intercept_show_in_folder: bool,
}

/// First `Directory\shell\open|explore` command owned by another app, if any. Luna never
/// overwrites those, so "Show in folder" interception stays off while one exists.
pub fn intercept_conflict(base: &str, exe: &str) -> Option<String> {
    INTERCEPT_SUBS.iter().find_map(|sub| {
        let cmd = winreg::get_str(&classes(base, &format!(r"{sub}\command")), None)?;
        (!cmd.trim().is_empty() && !is_luna_command(&cmd, Some(exe))).then_some(cmd)
    })
}

fn command_exe(cmd: &str) -> &str {
    let t = cmd.trim_start();
    if let Some(rest) = t.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest)
    } else {
        t.split_whitespace().next().unwrap_or(t)
    }
}

fn is_luna_command(cmd: &str, exe: Option<&str>) -> bool {
    let target = command_exe(cmd);
    if target.is_empty() {
        return false;
    }
    match exe {
        Some(e) => target.eq_ignore_ascii_case(e),
        None => Path::new(target)
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("luna.exe")),
    }
}

fn set_default_verb(shell: &str, exe_cmd: &str) -> Result<(), CoreError> {
    winreg::set_str(&format!(r"{shell}\{VERB}"), None, "Open in Luna")?;
    winreg::set_str(&format!(r"{shell}\{VERB}\command"), None, exe_cmd)?;
    winreg::set_str(shell, None, VERB)
}

fn clear_default_verb(shell: &str, exe: Option<&str>) -> Result<(), CoreError> {
    let cmd_key = format!(r"{shell}\{VERB}\command");
    if let Some(cmd) = winreg::get_str(&cmd_key, None) {
        if is_luna_command(&cmd, exe) {
            winreg::delete_tree(&format!(r"{shell}\{VERB}"))?;
        }
    }
    if winreg::get_str(shell, None).as_deref() == Some(VERB)
        && winreg::get_str(&cmd_key, None).is_none()
    {
        winreg::delete_value(shell, None)?;
    }
    Ok(())
}

fn clear_command_if_luna(cmd_key: &str, exe: Option<&str>) -> Result<(), CoreError> {
    if let Some(cmd) = winreg::get_str(cmd_key, None) {
        if is_luna_command(&cmd, exe) {
            winreg::delete_tree(cmd_key)?;
        }
    }
    Ok(())
}

/// Points folders, drives and Win+E at `exe`. `base` is `Software\Classes` in real use.
pub fn enable(base: &str, exe: &str) -> Result<(), CoreError> {
    enable_with_options(base, exe, DefaultFmOptions::default())
}

/// Points folders, drives, Win+E, and optional extended folder verbs at `exe` (HKCU only).
pub fn enable_with_options(base: &str, exe: &str, opts: DefaultFmOptions) -> Result<(), CoreError> {
    if opts.intercept_show_in_folder && intercept_conflict(base, exe).is_some() {
        return Err(CoreError::AccessDenied(
            r"Directory\shell\open (another app opens folders)".into(),
        ));
    }
    let open = format!("\"{exe}\" \"%1\"");
    for class in ["Directory", "Drive"] {
        set_default_verb(&classes(base, &format!(r"{class}\shell")), &open)?;
    }
    // Older builds set a Background default verb; it had no effect, so drop it if it is ours.
    clear_default_verb(&classes(base, r"Directory\Background\shell"), Some(exe))?;
    if opts.intercept_show_in_folder {
        for sub in INTERCEPT_SUBS {
            let cmd = classes(base, &format!(r"{sub}\command"));
            winreg::set_str(&cmd, None, &open)?;
            winreg::set_str(&cmd, Some("DelegateExecute"), "")?;
        }
    }
    let win_e = classes(
        base,
        &format!(r"CLSID\{WIN_E_CLSID}\shell\opennewwindow\command"),
    );
    winreg::set_str(&win_e, None, &format!("\"{exe}\""))?;
    // An empty DelegateExecute makes Explorer run the command instead of its own handler.
    winreg::set_str(&win_e, Some("DelegateExecute"), "")?;
    notify();
    Ok(())
}

/// Removes `Directory\shell\open|explore\command` keys only when owned by `exe`.
pub fn clear_intercept(base: &str, exe: Option<&str>) -> Result<(), CoreError> {
    for sub in INTERCEPT_SUBS {
        clear_command_if_luna(&classes(base, &format!(r"{sub}\command")), exe)?;
    }
    notify();
    Ok(())
}

/// Undoes [`enable`]: removes only Luna-owned HKCU verbs and Win+E CLSID entries.
pub fn disable(base: &str, exe: Option<&str>) -> Result<(), CoreError> {
    for class in ["Directory", r"Directory\Background", "Drive", "Folder"] {
        clear_default_verb(&classes(base, &format!(r"{class}\shell")), exe)?;
    }
    for sub in [
        r"Directory\shell\explore",
        r"Directory\shell\open",
        r"Folder\shell\open",
    ] {
        clear_command_if_luna(&classes(base, &format!(r"{sub}\command")), exe)?;
    }
    let win_e_root = classes(base, &format!(r"CLSID\{WIN_E_CLSID}"));
    let win_e_cmd = format!(r"{win_e_root}\shell\opennewwindow\command");
    if winreg::get_str(&win_e_cmd, None).is_some_and(|c| is_luna_command(&c, exe)) {
        winreg::delete_tree(&win_e_root)?;
    }
    notify();
    Ok(())
}

/// `true` when folders currently open in `exe`.
pub fn is_enabled(base: &str, exe: &str) -> bool {
    let cmd = winreg::get_str(
        &classes(base, &format!(r"Directory\shell\{VERB}\command")),
        None,
    );
    let default = winreg::get_str(&classes(base, r"Directory\shell"), None);
    default.as_deref() == Some(VERB) && cmd.is_some_and(|c| is_luna_command(&c, Some(exe)))
}

/// Tells Explorer that file associations changed.
fn notify() {
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    // SAFETY: A notification without item pointers.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

#[cfg(test)]
#[path = "default_fm_tests.rs"]
mod tests;
