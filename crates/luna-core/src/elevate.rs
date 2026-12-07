//! UAC elevation helpers and hardened CLI job encoding for short-lived `luna-admin.exe`.

use std::path::{Path, PathBuf};

use crate::ops::OpKind;
use crate::path::to_wide_z;
use crate::CoreError;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, HWND};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

const JOB_PREFIX: &str = "--job=";
const MAX_RAW_JOB_BYTES: usize = 12 * 1024;
const MAX_CLI_ARG_BYTES: usize = 16 * 1024;
const MAX_JOB_SOURCES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdminJob {
    Op {
        kind: OpKind,
        dest: Option<String>,
        sources: Vec<String>,
    },
    Rename {
        path: String,
        new_name: String,
    },
    Index,
}

/// Returns `true` when an operation failure is caused by insufficient permissions.
pub fn is_access_denied(err: &CoreError) -> bool {
    match err {
        CoreError::AccessDenied(_) => true,
        CoreError::Win32 { code, .. } => matches!(
            *code,
            5 | 0x8007_0005 | 0x8027_0002 | 0x8027_0020..=0x8027_0025
        ),
        CoreError::InvalidPath(_)
        | CoreError::NotFound(_)
        | CoreError::NotADirectory(_)
        | CoreError::AuthFailed(_)
        | CoreError::NetworkUnavailable(_)
        | CoreError::WslUnavailable(_) => false,
    }
}

pub fn default_admin_exe() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|p| p.with_file_name("luna-admin.exe"))
}

impl AdminJob {
    pub fn encode(&self) -> String {
        match self {
            Self::Index => "index\n".to_owned(),
            Self::Rename { path, new_name } => format!(
                "rename\t{}\t{}\n",
                path.replace(['\t', '\r', '\n'], ""),
                new_name.replace(['\t', '\r', '\n'], "")
            ),
            Self::Op {
                kind,
                dest,
                sources,
            } => {
                let k = match kind {
                    OpKind::Copy => "copy",
                    OpKind::Move => "move",
                    OpKind::Recycle => "recycle",
                    OpKind::Delete => "delete",
                };
                let mut s = format!(
                    "op\t{k}\t{}\n",
                    dest.as_deref()
                        .unwrap_or("")
                        .replace(['\t', '\r', '\n'], "")
                );
                for src in sources {
                    s.push_str(&src.replace(['\r', '\n'], ""));
                    s.push('\n');
                }
                s
            }
        }
    }

    pub fn decode(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let head = lines.next()?.trim_end_matches('\r');
        if head == "index" {
            return lines.next().is_none().then_some(Self::Index);
        }
        let mut parts = head.splitn(3, '\t');
        match parts.next()? {
            "rename" => {
                if lines.next().is_some() {
                    return None;
                }
                let path = parts.next()?.to_owned();
                let new_name = parts.next()?.to_owned();
                (!path.is_empty() && !new_name.is_empty())
                    .then_some(Self::Rename { path, new_name })
            }
            "op" => {
                let kind = match parts.next()? {
                    "copy" => OpKind::Copy,
                    "move" => OpKind::Move,
                    "recycle" => OpKind::Recycle,
                    "delete" => OpKind::Delete,
                    _ => return None,
                };
                let dest_s = parts.next()?.trim();
                let dest = (!dest_s.is_empty()).then(|| dest_s.to_owned());
                let sources: Vec<String> = lines
                    .map(|l| l.trim_end_matches('\r').to_owned())
                    .filter(|l| !l.is_empty())
                    .collect();
                (!sources.is_empty() && sources.len() <= MAX_JOB_SOURCES).then_some(Self::Op {
                    kind,
                    dest,
                    sources,
                })
            }
            _ => None,
        }
    }

    /// Encodes the job as a single `--job=<base64url>` CLI argument (atomic across UAC).
    pub fn encode_cli_arg(&self) -> Result<String, CoreError> {
        let raw = self.encode();
        if raw.len() > MAX_RAW_JOB_BYTES {
            return Err(CoreError::InvalidPath("Elevation job too large".into()));
        }
        let arg = format!("{JOB_PREFIX}{}", b64url_encode(raw.as_bytes()));
        if arg.len() > MAX_CLI_ARG_BYTES {
            return Err(CoreError::InvalidPath(
                "Elevation job CLI arg too large".into(),
            ));
        }
        Ok(arg)
    }
}

/// Decodes `--job=<base64url>` CLI input and rejects malformed, truncated, or oversized payloads.
pub fn decode_cli_arg(arg: &str) -> Result<AdminJob, CoreError> {
    if arg.len() > MAX_CLI_ARG_BYTES {
        return Err(CoreError::InvalidPath(
            "Elevation argument too large".into(),
        ));
    }
    let payload = arg
        .strip_prefix(JOB_PREFIX)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CoreError::InvalidPath("Missing job prefix".into()))?;
    let bytes = b64url_decode(payload)
        .filter(|b| b.len() <= MAX_RAW_JOB_BYTES)
        .ok_or_else(|| CoreError::InvalidPath("Corrupt job payload".into()))?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| CoreError::InvalidPath("Non-UTF8 job payload".into()))?;
    AdminJob::decode(text).ok_or_else(|| CoreError::InvalidPath("Invalid job structure".into()))
}

/// Validates every job target inside the elevated helper before touching the filesystem:
/// paths must be absolute local drive paths without UNC/device prefixes or traversal, and must exist.
pub fn validate_job(job: &AdminJob) -> Result<(), CoreError> {
    match job {
        AdminJob::Index => Ok(()),
        AdminJob::Rename { path, new_name } => {
            validate_abs_path(path)?;
            validate_filename(new_name)
        }
        AdminJob::Op {
            kind,
            dest,
            sources,
        } => {
            if sources.is_empty() || sources.len() > MAX_JOB_SOURCES {
                return Err(CoreError::InvalidPath("Invalid source count".into()));
            }
            for src in sources {
                validate_abs_path(src)?;
            }
            match kind {
                OpKind::Copy | OpKind::Move => {
                    let d = dest
                        .as_deref()
                        .ok_or_else(|| CoreError::InvalidPath("Missing destination".into()))?;
                    validate_abs_path(d)?;
                    if !Path::new(d).is_dir() {
                        return Err(CoreError::NotADirectory(d.to_owned()));
                    }
                }
                OpKind::Recycle | OpKind::Delete => {
                    if dest.is_some() {
                        return Err(CoreError::InvalidPath("Unexpected destination".into()));
                    }
                }
            }
            Ok(())
        }
    }
}

fn validate_abs_path(raw: &str) -> Result<(), CoreError> {
    if raw.is_empty()
        || raw.chars().any(|c| c == '\0' || c.is_control())
        || raw.starts_with(r"\\")
        || raw.starts_with("//")
    {
        return Err(CoreError::InvalidPath(raw.to_owned()));
    }
    let b = raw.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || (b[2] != b'\\' && b[2] != b'/')
    {
        return Err(CoreError::InvalidPath(raw.to_owned()));
    }
    if raw[3..].split(['\\', '/']).any(|seg| seg == "..") {
        return Err(CoreError::InvalidPath(raw.to_owned()));
    }
    if !Path::new(raw).exists() {
        return Err(CoreError::NotFound(raw.to_owned()));
    }
    Ok(())
}

fn validate_filename(name: &str) -> Result<(), CoreError> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name
            .chars()
            .any(|c| c == '\0' || c.is_control() || matches!(c, '\\' | '/' | ':'))
    {
        return Err(CoreError::InvalidPath(name.to_owned()));
    }
    Ok(())
}

fn b64url_encode(data: &[u8]) -> String {
    const ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = *chunk.get(1).unwrap_or(&0) as usize;
        let b2 = *chunk.get(2).unwrap_or(&0) as usize;
        out.push(ALPHA[b0 >> 2] as char);
        out.push(ALPHA[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        if chunk.len() > 1 {
            out.push(ALPHA[((b1 & 0x0F) << 2) | (b2 >> 6)] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHA[b2 & 0x3F] as char);
        }
    }
    out
}

fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    if s.is_empty() || s.len() % 4 == 1 {
        return None;
    }
    let val = |c: u8| -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'-' => Some(62),
            b'_' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    for chunk in s.as_bytes().chunks(4) {
        let c0 = val(chunk[0])?;
        let c1 = val(chunk[1])?;
        out.push((c0 << 2) | (c1 >> 4));
        if chunk.len() >= 3 {
            let c2 = val(chunk[2])?;
            out.push((c1 << 4) | (c2 >> 2));
            if chunk.len() == 4 {
                let c3 = val(chunk[3])?;
                out.push((c2 << 6) | c3);
            }
        }
    }
    Some(out)
}

/// Runs `luna-admin.exe` elevated via UAC `"runas"` passing the job directly on CLI.
/// Returns `Ok(false)` if UAC was cancelled.
pub fn run_elevated(owner: Option<HWND>, job: &AdminJob) -> Result<bool, CoreError> {
    let admin = default_admin_exe()
        .filter(|p| p.is_file())
        .ok_or_else(|| CoreError::InvalidPath("luna-admin.exe not found".into()))?;
    let param = job.encode_cli_arg()?;
    let file_w = to_wide_z(&admin.to_string_lossy());
    let param_w = to_wide_z(&param);
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: owner.unwrap_or_default(),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: PCWSTR(param_w.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `file_w`, `param_w`, and `sei` remain valid across synchronous ShellExecuteExW.
    let ok = unsafe { ShellExecuteExW(&raw mut sei) };
    if let Err(e) = ok {
        // SAFETY: Reads thread last Win32 error code immediately after ShellExecuteExW failure.
        let code = unsafe { GetLastError() };
        if code == ERROR_CANCELLED || e.code().0 as u32 == 0x8007_04C7 {
            return Ok(false);
        }
        return Err(CoreError::from_win32(code.0, "UAC elevation"));
    }
    if sei.hProcess.is_invalid() {
        return Ok(false);
    }
    let mut exit_code = 1u32;
    // SAFETY: `sei.hProcess` was created by `ShellExecuteExW` and is closed immediately after.
    unsafe {
        let _ = WaitForSingleObject(sei.hProcess, INFINITE);
        let _ = GetExitCodeProcess(sei.hProcess, &raw mut exit_code);
        let _ = CloseHandle(sei.hProcess);
    }
    if exit_code == 0 {
        Ok(true)
    } else {
        Err(CoreError::AccessDenied("Elevated operation failed".into()))
    }
}

#[cfg(test)]
#[path = "elevate_tests.rs"]
mod tests;
