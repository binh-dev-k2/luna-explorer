//! Non-hooking `IShellWindows` COM integration & CLI `--select` / Show-in-folder resolution.

use std::path::Path;

use windows::core::Interface;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Shell::{IShellWindows, IWebBrowserApp, ShellWindows};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchTarget {
    DefaultHome,
    Folder(String),
    SelectFile { dir: String, name: String },
}

/// Resolves CLI arguments (`--select <file>`, `--select=<file>`, `/select,<file>`, direct `<file>`,
/// or `<folder>`) without hooking.
pub fn resolve_launch_target(args: &[String]) -> LaunchTarget {
    for (i, a) in args.iter().enumerate() {
        let trimmed = a.trim();
        let lc = trimmed.to_ascii_lowercase();
        if lc == "--select" || lc == "/select" || lc == "/select," {
            if let Some(raw) = args.get(i + 1) {
                return split_file_target(unquote(raw));
            }
        }
        if let Some(rest) = trimmed
            .strip_prefix("--select=")
            .or_else(|| strip_prefix_ignore_case(trimmed, "/select,"))
        {
            if !rest.trim().is_empty() {
                return split_file_target(unquote(rest));
            }
        }
    }
    let Some(first) = args
        .iter()
        .find(|a| !a.trim().is_empty() && !a.starts_with("--") && !a.starts_with('/'))
    else {
        return LaunchTarget::DefaultHome;
    };
    let clean = unquote(first);
    let resolved = if clean.starts_with("file:///") {
        decode_file_url(clean).unwrap_or_else(|| clean.to_owned())
    } else {
        clean.to_owned()
    };
    let p = Path::new(&resolved);
    if p.is_file() && crate::zip_vfs::split_zip_path(&resolved).is_none() {
        return split_file_target(&resolved);
    }
    LaunchTarget::Folder(resolved)
}

fn unquote(s: &str) -> &str {
    let t = s.trim();
    t.strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .unwrap_or(t)
}

fn strip_prefix_ignore_case<'a>(s: &'a str, pat: &str) -> Option<&'a str> {
    if s.len() >= pat.len() && s[..pat.len()].eq_ignore_ascii_case(pat) {
        Some(&s[pat.len()..])
    } else {
        None
    }
}

fn split_file_target(raw: &str) -> LaunchTarget {
    let p = Path::new(raw);
    match (
        p.parent().filter(|par| !par.as_os_str().is_empty()),
        p.file_name(),
    ) {
        (Some(dir), Some(name)) => LaunchTarget::SelectFile {
            dir: dir.to_string_lossy().into_owned(),
            name: name.to_string_lossy().into_owned(),
        },
        _ => LaunchTarget::Folder(raw.to_owned()),
    }
}

/// Queries open Explorer shell windows via `IShellWindows` (`file://` URLs decoded cleanly).
pub fn open_shell_folders() -> Vec<String> {
    // SAFETY: Standard read-only COM query to Windows ShellWindows on a COM-initialized thread.
    let Ok(sw): Result<IShellWindows, _> =
        (unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) })
    else {
        return Vec::new();
    };
    // SAFETY: `Count()` returns current count of registered shell windows.
    let count = unsafe { sw.Count() }.unwrap_or(0).clamp(0, 128);
    let mut out = Vec::new();
    for i in 0..count {
        let idx = windows::Win32::System::Variant::VARIANT::from(i);
        // SAFETY: `Item` returns IDispatch for index `0..count`; cast checks `IWebBrowserApp`.
        let Ok(disp) = (unsafe { sw.Item(&idx) }) else {
            continue;
        };
        let Ok(app) = disp.cast::<IWebBrowserApp>() else {
            continue;
        };
        // SAFETY: `LocationURL()` allocates a BSTR owned by `windows::core::BSTR`.
        let Ok(url) = (unsafe { app.LocationURL() }) else {
            continue;
        };
        let s = url.to_string();
        if let Some(local) = decode_file_url(&s) {
            out.push(local);
        }
    }
    out
}

fn decode_file_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file:///")?;
    let bytes = rest.as_bytes();
    let mut raw = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    raw.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        raw.push(if bytes[i] == b'/' { b'\\' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8(raw).ok().filter(|p| !p.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_select_flag_and_file_urls() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("demo.txt");
        std::fs::write(&file, "hi").unwrap();
        let fs = file.to_string_lossy().into_owned();
        let dir = tmp.path().to_string_lossy().into_owned();

        assert_eq!(
            resolve_launch_target(&["--select".into(), fs.clone()]),
            LaunchTarget::SelectFile {
                dir: dir.clone(),
                name: "demo.txt".into(),
            }
        );
        assert_eq!(
            resolve_launch_target(std::slice::from_ref(&fs)),
            LaunchTarget::SelectFile {
                dir: dir.clone(),
                name: "demo.txt".into(),
            }
        );
        assert_eq!(
            resolve_launch_target(&[format!("/select,\"{fs}\"")]),
            LaunchTarget::SelectFile {
                dir: dir.clone(),
                name: "demo.txt".into(),
            }
        );
        assert_eq!(
            resolve_launch_target(&[format!("--select={fs}")]),
            LaunchTarget::SelectFile {
                dir: dir.clone(),
                name: "demo.txt".into(),
            }
        );
        let furl = format!("file:///{}", fs.replace('\\', "/"));
        assert_eq!(
            resolve_launch_target(&[furl]),
            LaunchTarget::SelectFile {
                dir,
                name: "demo.txt".into(),
            }
        );
        assert_eq!(
            decode_file_url("file:///D:/My%20Docs/Reports"),
            Some(r"D:\My Docs\Reports".into())
        );
    }
}
