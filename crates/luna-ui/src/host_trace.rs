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
