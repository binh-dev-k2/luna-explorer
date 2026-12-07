//! Optional trace log helpers (`LUNA_TRACE`) for `host`.

/// Writes a trace line to `luna-trace.log` when `LUNA_TRACE` is set.
pub(super) fn trace_line(line: &str) {
    use std::io::Write;
    thread_local! { static ON: bool = std::env::var_os("LUNA_TRACE").is_some(); }
    if !ON.with(|on| *on) {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("luna-trace.log")
    {
        let _ = writeln!(f, "{line}");
    }
}

pub(super) fn trace_error(e: &windows::core::Error) {
    eprintln!("luna: {e}");
    trace_line(&format!("ERROR {e} ({:?})", e.code()));
}

pub(super) fn trace_msg(msg: u32) {
    trace_line(&format!("{:?} 0x{msg:04X}", std::time::SystemTime::now()));
}

/// Loads icon resource `#1` from `instance` at system large or small icon size.
pub(super) fn exe_icon(
    instance: windows::Win32::Foundation::HINSTANCE,
    small: bool,
) -> windows::Win32::UI::WindowsAndMessaging::HICON {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, LoadImageW, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXICON, SM_CXSMICON,
        SM_CYICON, SM_CYSMICON,
    };
    let (cx_id, cy_id) = if small {
        (SM_CXSMICON, SM_CYSMICON)
    } else {
        (SM_CXICON, SM_CYICON)
    };
    // SAFETY: Resource ID `1` from our own module; falls back to `HICON::default()` if absent.
    unsafe {
        let w = GetSystemMetrics(cx_id);
        let h = GetSystemMetrics(cy_id);
        LoadImageW(
            Some(instance),
            PCWSTR(std::ptr::without_provenance(1)),
            IMAGE_ICON,
            w,
            h,
            LR_DEFAULTCOLOR,
        )
        .ok()
        .map(|handle| HICON(handle.0))
        .unwrap_or_default()
    }
}
